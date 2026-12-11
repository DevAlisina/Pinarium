#include <stdint.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>
#include "sim_avr.h"
#include "sim_core.h"
#include "avr_ioport.h"
#include "avr_uart.h"
#include "avr_spi.h"
#include "avr_twi.h"
#include "avr_adc.h"
#include "avr_timer.h"

enum {
    EVENT_GPIO, EVENT_UART, EVENT_SPI, EVENT_I2C_START,
    EVENT_I2C_WRITE, EVENT_I2C_READ, EVENT_I2C_STOP, EVENT_ADC
};
typedef uint32_t (*event_fn)(void *, uint32_t, uint64_t, uint32_t, uint32_t);

typedef struct {
    avr_t *avr;
    event_fn event;
    void *context;
    uint32_t input_mask, input_levels;
    int uart_blocked;
    int adc_pending;
    uint8_t adc_channel;
    avr_irq_t *uart_in, *spi_in, *twi_in;
    avr_irq_t *compare[6];
} pav_t;

static const char ports[] = {'D', 'B', 'C'};
static const unsigned offsets[] = {0, 8, 14};
static const unsigned masks[] = {255, 63, 63};

static const struct {
    unsigned pin, control, shift;
    char timer;
    unsigned comparator;
} compare_pins[] = {
    {6, 0x44, 6, '0', AVR_TIMER_COMPA},
    {5, 0x44, 4, '0', AVR_TIMER_COMPB},
    {9, 0x80, 6, '1', AVR_TIMER_COMPA},
    {10, 0x80, 4, '1', AVR_TIMER_COMPB},
    {11, 0xb0, 6, '2', AVR_TIMER_COMPA},
    {3, 0xb0, 4, '2', AVR_TIMER_COMPB},
};

static avr_irq_t *irq(avr_t *avr, uint32_t primary, uint32_t fallback, int index) {
    avr_irq_t *out = avr_io_getirq(avr, primary, index);
    return out ? out : avr_io_getirq(avr, fallback, index);
}

static uint32_t event(pav_t *p, unsigned kind, unsigned a, unsigned b) {
    return p->event(p->context, kind, p->avr->cycle, a, b);
}

static void port_state(pav_t *p, uint32_t *enabled, uint32_t *levels) {
    *enabled = *levels = 0;
    for (unsigned i = 0; i < 3; ++i) {
        avr_ioport_state_t state = {0};
        if (avr_ioctl(p->avr, AVR_IOCTL_IOPORT_GETSTATE(ports[i]), &state) == 0) {
            *enabled |= (state.ddr & masks[i]) << offsets[i];
            *levels |= (state.port & masks[i]) << offsets[i];
        }
    }
    // Compare outputs override the PORT latch while their pin mux is enabled.
    for (unsigned i = 0; i < 6; ++i) {
        uint32_t bit = 1u << compare_pins[i].pin;
        unsigned mode = (p->avr->data[compare_pins[i].control] >> compare_pins[i].shift) & 3;
        if (!mode || !(*enabled & bit)) continue;
        *levels = (*levels & ~bit) | ((p->compare[i]->value & 1) ? bit : 0);
    }
}

static void emit_gpio(pav_t *p) {
    uint32_t enabled, levels;
    port_state(p, &enabled, &levels);
    event(p, EVENT_GPIO, enabled, levels);
}

static uint32_t uart_baud(pav_t *p) {
    const uint8_t *d = p->avr->data;
    unsigned divisor = (d[0xc0] & 2) ? 8 : 16;
    unsigned ubrr = d[0xc4] | ((d[0xc5] & 15) << 8);
    return p->avr->frequency / (divisor * (ubrr + 1));
}

static void uart_out(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    pav_t *p = param;
    event(p, EVENT_UART, value & 255, uart_baud(p));
}
static void uart_xon(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    if (value) ((pav_t *)param)->uart_blocked = 0;
}
static void uart_xoff(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    ((pav_t *)param)->uart_blocked = value != 0;
}
static void spi_out(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    pav_t *p = param;
    uint32_t enabled, levels;
    port_state(p, &enabled, &levels);
    event(p, EVENT_GPIO, enabled, levels);
    uint32_t response = event(p, EVENT_SPI, value & 255, enabled & ~levels);
    avr_raise_irq(p->spi_in, response & 255);
}
static void twi_out(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    pav_t *p = param;
    avr_twi_msg_irq_t m = {0};
    m.u.v = value;
    unsigned flags = m.u.twi.msg, address = m.u.twi.addr;
    if (flags & TWI_COND_STOP) event(p, EVENT_I2C_STOP, address, 0);
    if (flags & TWI_COND_START) {
        if (event(p, EVENT_I2C_START, address, 0))
            avr_raise_irq(p->twi_in, avr_twi_irq_msg(TWI_COND_ACK, address, 1));
    }
    if (flags & TWI_COND_WRITE) {
        if (event(p, EVENT_I2C_WRITE, address, m.u.twi.data))
            avr_raise_irq(p->twi_in, avr_twi_irq_msg(TWI_COND_ACK, address, 1));
    }
    if (flags & TWI_COND_READ) {
        uint32_t byte = event(p, EVENT_I2C_READ, address, 0);
        avr_raise_irq(p->twi_in, avr_twi_irq_msg(TWI_COND_READ, address, byte & 255));
    }
}
static void adc_trigger(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq; (void)value;
    pav_t *p = param;
    p->adc_pending = 1;
    p->adc_channel = p->avr->data[0x7c] & 15;
}

void pav_destroy(pav_t *p) {
    if (!p) return;
    avr_terminate(p->avr);
    free(p->avr);
    free(p);
}

pav_t *pav_create(void *context, event_fn callback) {
    pav_t *p = calloc(1, sizeof(*p));
    if (!p) return NULL;
    p->avr = avr_make_mcu_by_name("atmega328p");
    if (!p->avr) { free(p); return NULL; }
    if (avr_init(p->avr) != 0) { free(p->avr); free(p); return NULL; }
    p->context = context;
    p->event = callback;
    p->avr->frequency = 16000000;
    p->avr->vcc = p->avr->avcc = p->avr->aref = 5000;
    p->avr->log = 0;

    uint32_t flags = 0;
    avr_ioctl(p->avr, AVR_IOCTL_UART_SET_FLAGS('0'), &flags);
    p->uart_in = avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ('0'), UART_IRQ_INPUT);
    avr_irq_t *uart = avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ('0'), UART_IRQ_OUTPUT);
    avr_irq_t *xon = avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ('0'), UART_IRQ_OUT_XON);
    avr_irq_t *xoff = avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ('0'), UART_IRQ_OUT_XOFF);
    p->spi_in = irq(p->avr, AVR_IOCTL_SPI_GETIRQ(0), AVR_IOCTL_SPI_GETIRQ('0'), SPI_IRQ_INPUT);
    avr_irq_t *spi = irq(p->avr, AVR_IOCTL_SPI_GETIRQ(0), AVR_IOCTL_SPI_GETIRQ('0'), SPI_IRQ_OUTPUT);
    p->twi_in = irq(p->avr, AVR_IOCTL_TWI_GETIRQ(0), AVR_IOCTL_TWI_GETIRQ('0'), TWI_IRQ_INPUT);
    avr_irq_t *twi = irq(p->avr, AVR_IOCTL_TWI_GETIRQ(0), AVR_IOCTL_TWI_GETIRQ('0'), TWI_IRQ_OUTPUT);
    avr_irq_t *adc = avr_io_getirq(p->avr, AVR_IOCTL_ADC_GETIRQ, ADC_IRQ_OUT_TRIGGER);
    if (!p->uart_in || !uart || !xon || !xoff || !p->spi_in || !spi ||
        !p->twi_in || !twi || !adc) { pav_destroy(p); return NULL; }
    for (unsigned i = 0; i < 6; ++i) {
        p->compare[i] = avr_io_getirq(p->avr,
            AVR_IOCTL_TIMER_GETIRQ(compare_pins[i].timer),
            TIMER_IRQ_OUT_COMP + compare_pins[i].comparator);
        if (!p->compare[i]) { pav_destroy(p); return NULL; }
    }
    avr_irq_register_notify(uart, uart_out, p);
    avr_irq_register_notify(xon, uart_xon, p);
    avr_irq_register_notify(xoff, uart_xoff, p);
    avr_irq_register_notify(spi, spi_out, p);
    avr_irq_register_notify(twi, twi_out, p);
    avr_irq_register_notify(adc, adc_trigger, p);
    return p;
}

void pav_reset(pav_t *p) {
    avr_reset(p->avr);
    p->uart_blocked = p->adc_pending = 0;
    p->input_mask = p->input_levels = 0;
    for (unsigned i = 0; i < 3; ++i) {
        avr_ioport_external_t ext = {.name = ports[i], .mask = 0, .value = 0};
        avr_ioctl(p->avr, AVR_IOCTL_IOPORT_SET_EXTERNAL(ports[i]), &ext);
    }
}
uint64_t pav_cycle(const pav_t *p) { return p->avr->cycle; }
uint32_t pav_pc(const pav_t *p) { return p->avr->pc; }
uint32_t pav_data_len(const pav_t *p) { return p->avr->ramend + 1; }
uint8_t pav_data(const pav_t *p, uint32_t address) {
    return address <= p->avr->ramend ? p->avr->data[address] : 0;
}
uint32_t pav_flash_len(const pav_t *p) { return p->avr->flashend + 1; }
int pav_write(pav_t *p, size_t offset, const uint8_t *data, size_t size) {
    size_t capacity = pav_flash_len(p);
    if (offset > capacity || size > capacity - offset) return -1;
    memcpy(p->avr->flash + offset, data, size);
    return 0;
}
void pav_inputs(pav_t *p, uint32_t mask, uint32_t levels) {
    levels &= mask;
    uint32_t changed = (p->input_mask ^ mask) | (p->input_levels ^ levels);
    if (!changed) return;
    for (unsigned i = 0; i < 3; ++i) {
        unsigned shift = offsets[i], portmask = masks[i];
        unsigned delta = (changed >> shift) & portmask;
        if (!delta) continue;
        avr_ioport_external_t ext = {
            .name = ports[i], .mask = (mask >> shift) & portmask,
            .value = (levels >> shift) & portmask
        };
        avr_ioctl(p->avr, AVR_IOCTL_IOPORT_SET_EXTERNAL(ports[i]), &ext);
        avr_ioport_state_t state = {0};
        avr_ioctl(p->avr, AVR_IOCTL_IOPORT_GETSTATE(ports[i]), &state);
        for (unsigned pin = 0; pin < 8; ++pin) {
            unsigned bit = 1u << pin;
            if (!(delta & bit) || (state.ddr & bit)) continue;
            avr_irq_t *input = avr_io_getirq(p->avr, AVR_IOCTL_IOPORT_GETIRQ(ports[i]), pin);
            unsigned value = ext.mask & bit ? ext.value : state.port;
            if (input) avr_raise_irq(input, (value & bit) != 0);
        }
    }
    p->input_mask = mask;
    p->input_levels = levels;
}
void pav_adc(pav_t *p, uint32_t channel, uint32_t millivolts) {
    if (channel >= 6) return;
    avr_irq_t *input = avr_io_getirq(p->avr, AVR_IOCTL_ADC_GETIRQ, ADC_IRQ_ADC0 + channel);
    if (input) avr_raise_irq(input, millivolts);
}
size_t pav_uart_send(pav_t *p, const uint8_t *data, size_t size) {
    size_t n = 0;
    while (n < size && !p->uart_blocked) avr_raise_irq(p->uart_in, data[n++]);
    return n;
}
uint32_t pav_uart_baud(pav_t *p) { return uart_baud(p); }

int pav_step(pav_t *p) {
    avr_t *a = p->avr;
    if (a->state == cpu_Running) {
        a->run_cycle_limit = a->run_cycle_count = 1;
        a->pc = avr_run_one(a);
    } else if (a->state == cpu_Sleeping) {
        ++a->cycle;
    }
    if (a->state == cpu_Running || a->state == cpu_Sleeping) {
        avr_cycle_timer_process(a);
        if (a->interrupt_state) avr_service_interrupts(a);
    }
    emit_gpio(p);
    if (p->adc_pending && !(a->data[0x7a] & 0x40)) {
        unsigned raw = a->data[0x78] | ((unsigned)a->data[0x79] << 8);
        if (a->data[0x7c] & 0x20) raw >>= 6;
        event(p, EVENT_ADC, p->adc_channel, raw & 1023);
        p->adc_pending = 0;
    }
    if (a->state == cpu_Running || a->state == cpu_Sleeping) return 0;
    if (a->state == cpu_Done || a->state == cpu_Stopped) return 1;
    return -1;
}
