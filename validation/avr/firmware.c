#include <avr/io.h>
#include <util/delay.h>
#include <util/twi.h>
#include <stdint.h>

static void serial(const char *s) {
    while (*s) {
        while (!(UCSR0A & _BV(UDRE0))) {}
        UDR0 = *s++;
    }
}
static uint8_t twi(uint8_t flags) {
    TWCR = _BV(TWINT) | _BV(TWEN) | flags;
    while (!(TWCR & _BV(TWINT))) {}
    return TW_STATUS;
}
static uint8_t register_write(void) {
    TWSR = 0;
    TWBR = 72;
    if (twi(_BV(TWSTA)) != TW_START) return 0;
    TWDR = 0xa0;
    if (twi(0) != TW_MT_SLA_ACK) return 0;
    TWDR = 16;
    if (twi(0) != TW_MT_DATA_ACK) return 0;
    TWDR = 42;
    if (twi(0) != TW_MT_DATA_ACK) return 0;

    if (twi(_BV(TWSTA)) != TW_REP_START) return 0;
    TWDR = 0xa0;
    if (twi(0) != TW_MT_SLA_ACK) return 0;
    TWDR = 16;
    if (twi(0) != TW_MT_DATA_ACK) return 0;
    if (twi(_BV(TWSTA)) != TW_REP_START) return 0;
    TWDR = 0xa1;
    if (twi(0) != TW_MR_SLA_ACK) return 0;
    if (twi(0) != TW_MR_DATA_NACK || TWDR != 42) return 0;
    TWCR = _BV(TWINT) | _BV(TWEN) | _BV(TWSTO);
    while (TWCR & _BV(TWSTO)) {}
    return 1;
}
int main(void) {
    UBRR0 = 103;
    UCSR0B = _BV(TXEN0) | _BV(RXEN0);
    UCSR0C = _BV(UCSZ01) | _BV(UCSZ00);
    DDRD = _BV(PD3) | _BV(PD4) | _BV(PD7);
    TCCR2A = _BV(COM2B1) | _BV(WGM21) | _BV(WGM20);
    TCCR2B = _BV(CS22);
    OCR2B = 128;

    PORTD |= _BV(PD4);
    _delay_us(12);
    PORTD &= ~_BV(PD4);
    uint16_t limit = 60000;
    while (!(PIND & _BV(PD5)) && --limit) {}
    if (!limit) { serial("ECHO_TIMEOUT\n"); for (;;) {} }
    limit = 60000;
    while ((PIND & _BV(PD5)) && --limit) {}
    if (!limit) { serial("ECHO_STUCK\n"); for (;;) {} }

    ADMUX = _BV(REFS0);
    ADCSRA = _BV(ADEN) | _BV(ADPS2) | _BV(ADPS1) | _BV(ADPS0);
    ADCSRA |= _BV(ADSC);
    while (ADCSRA & _BV(ADSC)) {}
    if (ADC < 500 || ADC > 524) { serial("ADC_FAIL\n"); for (;;) {} }

    DDRB = _BV(PB2) | _BV(PB3) | _BV(PB5);
    PORTB |= _BV(PB2);
    SPCR = _BV(SPE) | _BV(MSTR) | _BV(SPR0);
    PORTB &= ~_BV(PB2);
    SPDR = 0x55;
    while (!(SPSR & _BV(SPIF))) {}
    uint8_t value = SPDR;
    PORTB |= _BV(PB2);
    if (value != 165) { serial("SPI_FAIL\n"); for (;;) {} }
    if (!register_write()) { serial("I2C_FAIL\n"); for (;;) {} }

    PORTD |= _BV(PD7);
    serial("PINARIUM_AVR_OK\n");
    for (;;) {}
}
