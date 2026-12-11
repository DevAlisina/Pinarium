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
#include "avr_eeprom.h"

enum {
    EVENT_GPIO, EVENT_UART, EVENT_SPI, EVENT_I2C_START,
    EVENT_I2C_WRITE, EVENT_I2C_READ, EVENT_I2C_STOP, EVENT_ADC
};
typedef uint32_t (*event_fn)(void *, uint32_t, uint64_t, uint64_t, uint64_t);
typedef __uint128_t pinmask_t;
typedef struct pav pav_t;
typedef struct {
    pav_t *owner;
    unsigned port;
    int blocked;
    avr_irq_t *input;
} uart_port_t;
typedef struct {
    unsigned pin, control, shift;
    char timer;
    unsigned comparator;
} compare_pin_t;
struct pav {
    avr_t *avr;
    event_fn event;
    void *context;
    pinmask_t input_mask, input_levels;
    unsigned layout, pin_count, uart_count, adc_count;
    const uint8_t *pin_map;
    const compare_pin_t *compare_pins;
    unsigned compare_count;
    uart_port_t uart[4];
    int adc_pending;
    uint8_t adc_channel;
    avr_irq_t *spi_in, *twi_in;
    avr_irq_t *compare[16];
};
#define PIN(port,bit) (((port)-'A')*8+(bit))
#define COUNT(a) (sizeof(a)/sizeof((a)[0]))
static const uint8_t small_pins[] = {
    PIN('D',0),PIN('D',1),PIN('D',2),PIN('D',3),PIN('D',4),PIN('D',5),PIN('D',6),PIN('D',7),
    PIN('B',0),PIN('B',1),PIN('B',2),PIN('B',3),PIN('B',4),PIN('B',5),
    PIN('C',0),PIN('C',1),PIN('C',2),PIN('C',3),PIN('C',4),PIN('C',5)
};
static const uint8_t mega_pins[] = {
    PIN('E',0),PIN('E',1),PIN('E',4),PIN('E',5),PIN('G',5),PIN('E',3),
    PIN('H',3),PIN('H',4),PIN('H',5),PIN('H',6),PIN('B',4),PIN('B',5),PIN('B',6),PIN('B',7),
    PIN('J',1),PIN('J',0),PIN('H',1),PIN('H',0),PIN('D',3),PIN('D',2),PIN('D',1),PIN('D',0),
    PIN('A',0),PIN('A',1),PIN('A',2),PIN('A',3),PIN('A',4),PIN('A',5),PIN('A',6),PIN('A',7),
    PIN('C',7),PIN('C',6),PIN('C',5),PIN('C',4),PIN('C',3),PIN('C',2),PIN('C',1),PIN('C',0),
    PIN('D',7),PIN('G',2),PIN('G',1),PIN('G',0),
    PIN('L',7),PIN('L',6),PIN('L',5),PIN('L',4),PIN('L',3),PIN('L',2),PIN('L',1),PIN('L',0),
    PIN('B',3),PIN('B',2),PIN('B',1),PIN('B',0),
    PIN('F',0),PIN('F',1),PIN('F',2),PIN('F',3),PIN('F',4),PIN('F',5),PIN('F',6),PIN('F',7),
    PIN('K',0),PIN('K',1),PIN('K',2),PIN('K',3),PIN('K',4),PIN('K',5),PIN('K',6),PIN('K',7)
};
static const uint8_t tiny_pins[] = {PIN('B',0),PIN('B',1),PIN('B',2),PIN('B',3),PIN('B',4),PIN('B',5)};
static const compare_pin_t small_compare[] = {
    {6,0x44,6,'0',AVR_TIMER_COMPA},{5,0x44,4,'0',AVR_TIMER_COMPB},
    {9,0x80,6,'1',AVR_TIMER_COMPA},{10,0x80,4,'1',AVR_TIMER_COMPB},
    {11,0xb0,6,'2',AVR_TIMER_COMPA},{3,0xb0,4,'2',AVR_TIMER_COMPB}
};
static const compare_pin_t mega_compare[] = {
    {13,0x80,2,'1',AVR_TIMER_COMPC},{13,0x44,6,'0',AVR_TIMER_COMPA},{4,0x44,4,'0',AVR_TIMER_COMPB},
    {11,0x80,6,'1',AVR_TIMER_COMPA},{12,0x80,4,'1',AVR_TIMER_COMPB},
    {10,0xb0,6,'2',AVR_TIMER_COMPA},{9,0xb0,4,'2',AVR_TIMER_COMPB},
    {5,0x90,6,'3',AVR_TIMER_COMPA},{2,0x90,4,'3',AVR_TIMER_COMPB},{3,0x90,2,'3',AVR_TIMER_COMPC},
    {6,0xa0,6,'4',AVR_TIMER_COMPA},{7,0xa0,4,'4',AVR_TIMER_COMPB},{8,0xa0,2,'4',AVR_TIMER_COMPC},
    {46,0x120,6,'5',AVR_TIMER_COMPA},{45,0x120,4,'5',AVR_TIMER_COMPB},{44,0x120,2,'5',AVR_TIMER_COMPC}
};
static const compare_pin_t tiny_compare[] = {
    {0,0x4a,6,'0',AVR_TIMER_COMPA},{1,0x4a,4,'0',AVR_TIMER_COMPB},
    {1,0x50,4,'1',AVR_TIMER_COMPA},{4,0x4c,4,'1',AVR_TIMER_COMPB}
};

static avr_irq_t *irq(avr_t *avr, uint32_t primary, uint32_t fallback, int index) {
    avr_irq_t *out = avr_io_getirq(avr, primary, index);
    return out ? out : avr_io_getirq(avr, fallback, index);
}

static uint32_t event(pav_t *p, unsigned kind, uint64_t a, uint64_t b) {
    return p->event(p->context, kind, p->avr->cycle, a, b);
}

static void port_state(pav_t *p, pinmask_t *enabled, pinmask_t *levels) {
    *enabled = *levels = 0;
    avr_ioport_state_t states[12] = {{0}};
    unsigned seen = 0;
    for (unsigned i = 0; i < p->pin_count; ++i) {
        unsigned port = p->pin_map[i] / 8, pin = p->pin_map[i] % 8;
        if (!(seen & (1u << port))) {
            avr_ioctl(p->avr, AVR_IOCTL_IOPORT_GETSTATE('A'+port), &states[port]);
            seen |= 1u << port;
        }
        pinmask_t bit = (pinmask_t)1 << i;
        if (states[port].ddr & (1u << pin)) *enabled |= bit;
        if (states[port].port & (1u << pin)) *levels |= bit;
    }
    for (unsigned i = 0; i < p->compare_count; ++i) {
        const compare_pin_t *c = &p->compare_pins[i];
        pinmask_t bit = (pinmask_t)1 << c->pin;
        unsigned mode = (p->avr->data[c->control] >> c->shift) & 3;
        if (!mode || !(*enabled & bit)) continue;
        *levels = (*levels & ~bit) | ((p->compare[i]->value & 1) ? bit : 0);
    }
}
static void emit_gpio(pav_t *p) {
    pinmask_t enabled, levels;
    port_state(p, &enabled, &levels);
    if (p->layout == 1) event(p, 8, (uint64_t)(enabled >> 64), (uint64_t)(levels >> 64));
    event(p, EVENT_GPIO, (uint64_t)enabled, (uint64_t)levels);
}

static uint32_t uart_baud(pav_t *p, unsigned port) {
    static const unsigned bases[] = {0xc0,0xc8,0xd0,0x130};
    if (port >= p->uart_count) return 0;
    const uint8_t *d = p->avr->data + bases[port];
    unsigned divisor = (d[0] & 2) ? 8 : 16;
    unsigned ubrr = d[4] | ((d[5] & 15) << 8);
    return p->avr->frequency / (divisor * (ubrr + 1));
}
static void uart_out(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    uart_port_t *u = param;
    event(u->owner, EVENT_UART, (value & 255) | (u->port << 8), uart_baud(u->owner,u->port));
}
static void uart_xon(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    if (value) ((uart_port_t *)param)->blocked = 0;
}
static void uart_xoff(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    ((uart_port_t *)param)->blocked = value != 0;
}
static void spi_out(avr_irq_t *irq, uint32_t value, void *param) {
    (void)irq;
    pav_t *p = param;
    emit_gpio(p);
    uint32_t response = event(p, EVENT_SPI, value & 255, 0);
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
    (void)irq;
    pav_t *p = param;
    union { uint32_t value; avr_adc_mux_t mux; } selection = {0};
    selection.value=value;
    p->adc_pending = selection.mux.kind == ADC_MUX_SINGLE;
    p->adc_channel = selection.mux.src;
}

void pav_destroy(pav_t *p) {
    if (!p) return;
    avr_terminate(p->avr);
    free(p->avr);
    free(p);
}

pav_t *pav_create(void *context, event_fn callback, const char *mcu,
                  unsigned layout, uint32_t frequency, uint32_t mv, unsigned adc_count) {
    pav_t *p = calloc(1, sizeof(*p));
    if (!p) return NULL;
    p->avr = avr_make_mcu_by_name(mcu);
    if (!p->avr) { free(p); return NULL; }
    if (avr_init(p->avr) != 0) { free(p->avr); free(p); return NULL; }
    p->context = context;
    p->event = callback;
    p->layout = layout;
    p->adc_count = adc_count;
    p->avr->frequency = frequency;
    p->avr->vcc = p->avr->avcc = p->avr->aref = mv;
    p->avr->log = 0;
    if (layout == 1) {
        p->pin_map=mega_pins; p->pin_count=COUNT(mega_pins);
        p->compare_pins=mega_compare; p->compare_count=COUNT(mega_compare); p->uart_count=4;
    } else if (layout == 2) {
        p->pin_map=tiny_pins; p->pin_count=COUNT(tiny_pins);
        p->compare_pins=tiny_compare; p->compare_count=COUNT(tiny_compare); p->uart_count=0;
    } else {
        p->pin_map=small_pins; p->pin_count=COUNT(small_pins);
        p->compare_pins=small_compare; p->compare_count=COUNT(small_compare); p->uart_count=1;
    }
    for (unsigned i=0;i<p->uart_count;++i) {
        uart_port_t *u=&p->uart[i]; u->owner=p; u->port=i;
        char name='0'+i;
        uint32_t flags=0;
        avr_ioctl(p->avr, AVR_IOCTL_UART_SET_FLAGS(name), &flags);
        u->input=avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ(name), UART_IRQ_INPUT);
        avr_irq_t *out=avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ(name), UART_IRQ_OUTPUT);
        avr_irq_t *xon=avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ(name), UART_IRQ_OUT_XON);
        avr_irq_t *xoff=avr_io_getirq(p->avr, AVR_IOCTL_UART_GETIRQ(name), UART_IRQ_OUT_XOFF);
        if (!u->input || !out || !xon || !xoff) {pav_destroy(p);return NULL;}
        avr_irq_register_notify(out,uart_out,u);
        avr_irq_register_notify(xon,uart_xon,u);
        avr_irq_register_notify(xoff,uart_xoff,u);
    }
    if (layout != 2) {
        p->spi_in = irq(p->avr, AVR_IOCTL_SPI_GETIRQ(0), AVR_IOCTL_SPI_GETIRQ('0'), SPI_IRQ_INPUT);
        avr_irq_t *spi = irq(p->avr, AVR_IOCTL_SPI_GETIRQ(0), AVR_IOCTL_SPI_GETIRQ('0'), SPI_IRQ_OUTPUT);
        p->twi_in = irq(p->avr, AVR_IOCTL_TWI_GETIRQ(0), AVR_IOCTL_TWI_GETIRQ('0'), TWI_IRQ_INPUT);
        avr_irq_t *twi = irq(p->avr, AVR_IOCTL_TWI_GETIRQ(0), AVR_IOCTL_TWI_GETIRQ('0'), TWI_IRQ_OUTPUT);
        if (!p->spi_in || !spi || !p->twi_in || !twi) {pav_destroy(p);return NULL;}
        avr_irq_register_notify(spi,spi_out,p);
        avr_irq_register_notify(twi,twi_out,p);
    }
    avr_irq_t *adc=avr_io_getirq(p->avr,AVR_IOCTL_ADC_GETIRQ,ADC_IRQ_OUT_TRIGGER);
    if (!adc) {pav_destroy(p);return NULL;}
    for (unsigned i=0;i<p->compare_count;++i) {
        p->compare[i]=avr_io_getirq(p->avr,AVR_IOCTL_TIMER_GETIRQ(p->compare_pins[i].timer),
            TIMER_IRQ_OUT_COMP+p->compare_pins[i].comparator);
        if (!p->compare[i]) {pav_destroy(p);return NULL;}
    }
    avr_irq_register_notify(adc,adc_trigger,p);
    return p;
}

void pav_reset(pav_t *p) {
    avr_reset(p->avr);
    p->adc_pending=0;
    for (unsigned i=0;i<p->uart_count;++i) p->uart[i].blocked=0;
    p->input_mask=p->input_levels=0;
    unsigned seen=0;
    for (unsigned i=0;i<p->pin_count;++i) {
        unsigned port=p->pin_map[i]/8;
        if (seen & (1u<<port)) continue;
        seen |= 1u<<port;
        avr_ioport_external_t ext={.name='A'+port,.mask=0,.value=0};
        avr_ioctl(p->avr,AVR_IOCTL_IOPORT_SET_EXTERNAL('A'+port),&ext);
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
int pav_write_aux(pav_t *p, unsigned space, size_t offset, const uint8_t *data, size_t size) {
    if (space==1) {
        if (offset>p->avr->e2end+1 || size>p->avr->e2end+1-offset) return -1;
        avr_eeprom_desc_t desc={.ee=(uint8_t *)data,.offset=offset,.size=size};
        return avr_ioctl(p->avr,AVR_IOCTL_EEPROM_SET,&desc)==-2 ? -1 : 0;
    }
    if (space==2 && offset<=3 && size<=3-offset) {memcpy(p->avr->fuse+offset,data,size);return 0;}
    if (space==3 && offset==0 && size==1) {p->avr->lockbits=data[0];return 0;}
    return -1;
}
void pav_inputs(pav_t *p, uint64_t mask_lo, uint64_t mask_hi, uint64_t levels_lo, uint64_t levels_hi) {
    pinmask_t mask=((pinmask_t)mask_hi<<64)|mask_lo;
    pinmask_t levels=(((pinmask_t)levels_hi<<64)|levels_lo)&mask;
    pinmask_t changed=(p->input_mask^mask)|(p->input_levels^levels);
    if (!changed) return;
    unsigned masks[12]={0},values[12]={0},deltas[12]={0};
    for (unsigned i=0;i<p->pin_count;++i) {
        unsigned port=p->pin_map[i]/8, bit=1u<<(p->pin_map[i]%8);
        pinmask_t index=(pinmask_t)1<<i;
        if (mask&index) masks[port]|=bit;
        if (levels&index) values[port]|=bit;
        if (changed&index) deltas[port]|=bit;
    }
    for (unsigned port=0;port<12;++port) {
        if (!deltas[port]) continue;
        avr_ioport_external_t ext={.name='A'+port,.mask=masks[port],.value=values[port]};
        avr_ioctl(p->avr,AVR_IOCTL_IOPORT_SET_EXTERNAL('A'+port),&ext);
        avr_ioport_state_t state={0};
        avr_ioctl(p->avr,AVR_IOCTL_IOPORT_GETSTATE('A'+port),&state);
        for (unsigned pin=0;pin<8;++pin) {
            unsigned bit=1u<<pin;
            if (!(deltas[port]&bit)||(state.ddr&bit)) continue;
            avr_irq_t *input=avr_io_getirq(p->avr,AVR_IOCTL_IOPORT_GETIRQ('A'+port),pin);
            unsigned value=ext.mask&bit?ext.value:state.port;
            if(input) avr_raise_irq(input,(value&bit)!=0);
        }
    }
    p->input_mask=mask; p->input_levels=levels;
}
void pav_adc(pav_t *p, uint32_t channel, uint32_t millivolts) {
    if (channel >= p->adc_count) return;
    avr_irq_t *input = avr_io_getirq(p->avr, AVR_IOCTL_ADC_GETIRQ, ADC_IRQ_ADC0 + channel);
    if (input) avr_raise_irq(input, millivolts);
}
size_t pav_uart_send(pav_t *p, unsigned port, const uint8_t *data, size_t size) {
    if (port>=p->uart_count) return 0;
    uart_port_t *u=&p->uart[port];
    size_t n=0;
    while (n<size && !u->blocked) avr_raise_irq(u->input,data[n++]);
    return n;
}
uint32_t pav_uart_baud(pav_t *p,unsigned port) {return uart_baud(p,port);}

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
    unsigned adc_control=p->layout==2?0x26:0x7a;
    unsigned adc_low=p->layout==2?0x24:0x78;
    unsigned adc_mux=p->layout==2?0x27:0x7c;
    if (p->adc_pending && !(a->data[adc_control] & 0x40)) {
        unsigned raw = a->data[adc_low] | ((unsigned)a->data[adc_low+1] << 8);
        if (a->data[adc_mux] & 0x20) raw >>= 6;
        event(p, EVENT_ADC, p->adc_channel, raw & 1023);
        p->adc_pending = 0;
    }
    if (a->state == cpu_Running || a->state == cpu_Sleeping) return 0;
    if (a->state == cpu_Done || a->state == cpu_Stopped) return 1;
    return -1;
}
