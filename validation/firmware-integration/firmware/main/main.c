#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include "driver/gpio.h"
#include "driver/ledc.h"
#include "driver/i2c.h"
#include "driver/spi_master.h"
#include "driver/uart.h"
#include "driver/i2s_std.h"
#include "esp_adc/adc_oneshot.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

#define CHECK(call) do { esp_err_t err = (call); if (err != ESP_OK) { \
    printf("DRIVER_ERROR %s %s\n", #call, esp_err_to_name(err)); return false; } } while (0)

static void result(const char *name, bool ok)
{
    printf("RESULT %s %s\n", name, ok ? "PASS" : "FAIL");
    fflush(stdout);
}

static void delay_us(uint32_t us)
{
    int64_t end = esp_timer_get_time() + us;
    while (esp_timer_get_time() < end) {}
}

static bool wait_level(gpio_num_t pin, int level, int64_t deadline)
{
    while (gpio_get_level(pin) != level) {
        if (esp_timer_get_time() >= deadline) return false;
    }
    return true;
}

static bool distance_test(void)
{
    CHECK(gpio_reset_pin(GPIO_NUM_4));
    CHECK(gpio_reset_pin(GPIO_NUM_5));
    CHECK(gpio_reset_pin(GPIO_NUM_6));
    CHECK(gpio_set_direction(GPIO_NUM_4, GPIO_MODE_OUTPUT));
    CHECK(gpio_set_direction(GPIO_NUM_5, GPIO_MODE_INPUT));
    CHECK(gpio_set_direction(GPIO_NUM_6, GPIO_MODE_OUTPUT));
    CHECK(gpio_set_level(GPIO_NUM_4, 0));
    delay_us(5);
    CHECK(gpio_set_level(GPIO_NUM_4, 1));
    delay_us(20);
    CHECK(gpio_set_level(GPIO_NUM_4, 0));
    int64_t deadline = esp_timer_get_time() + 30000;
    if (!wait_level(GPIO_NUM_5, 1, deadline)) {
        puts("ECHO_RISE_TIMEOUT");
        return false;
    }
    int64_t start = esp_timer_get_time();
    if (!wait_level(GPIO_NUM_5, 0, deadline)) {
        puts("ECHO_FALL_TIMEOUT");
        return false;
    }
    int64_t width = esp_timer_get_time() - start;
    printf("ECHO_US %lld\n", (long long)width);
    bool ok = width >= 2700 && width <= 3150;
    CHECK(gpio_set_level(GPIO_NUM_6, ok));
    return ok;
}

static bool button_test(void)
{
    CHECK(gpio_reset_pin(GPIO_NUM_3));
    CHECK(gpio_set_direction(GPIO_NUM_3, GPIO_MODE_INPUT));
    if (gpio_get_level(GPIO_NUM_3) != 0) return false;
    puts("BUTTON_READY");
    fflush(stdout);
    return wait_level(GPIO_NUM_3, 1, esp_timer_get_time() + 200000);
}

static bool pwm_test(void)
{
    const gpio_num_t outputs[] = {15, 16, 17, 18, 21};
    const int levels[] = {1, 1, 0, 0, 1};
    for (size_t i = 0; i < sizeof(outputs) / sizeof(outputs[0]); ++i) {
        CHECK(gpio_reset_pin(outputs[i]));
        CHECK(gpio_set_direction(outputs[i], GPIO_MODE_OUTPUT));
        CHECK(gpio_set_level(outputs[i], levels[i]));
    }
    ledc_timer_config_t servo_timer = {
        .speed_mode = LEDC_LOW_SPEED_MODE, .timer_num = LEDC_TIMER_0,
        .duty_resolution = LEDC_TIMER_14_BIT, .freq_hz = 50,
        .clk_cfg = LEDC_AUTO_CLK
    };
    CHECK(ledc_timer_config(&servo_timer));
    ledc_timer_config_t motor_timer = {
        .speed_mode = LEDC_LOW_SPEED_MODE, .timer_num = LEDC_TIMER_1,
        .duty_resolution = LEDC_TIMER_10_BIT, .freq_hz = 1000,
        .clk_cfg = LEDC_AUTO_CLK
    };
    CHECK(ledc_timer_config(&motor_timer));
    const int pins[] = {7, 19, 20, 38, 39};
    const uint32_t duties[] = {1229, 256, 512, 768, 384};
    for (int i = 0; i < 5; ++i) {
        ledc_channel_config_t ch = {
            .gpio_num = pins[i], .speed_mode = LEDC_LOW_SPEED_MODE,
            .channel = (ledc_channel_t)i, .timer_sel = i == 0 ? LEDC_TIMER_0 : LEDC_TIMER_1,
            .duty = duties[i], .hpoint = 0, .intr_type = LEDC_INTR_DISABLE
        };
        CHECK(ledc_channel_config(&ch));
    }
    vTaskDelay(pdMS_TO_TICKS(30));
    return true;
}

static bool i2c_init(void)
{
    i2c_config_t cfg = {
        .mode = I2C_MODE_MASTER, .sda_io_num = 8, .scl_io_num = 9,
        .sda_pullup_en = GPIO_PULLUP_ENABLE, .scl_pullup_en = GPIO_PULLUP_ENABLE,
        .master.clk_speed = 100000
    };
    CHECK(i2c_param_config(I2C_NUM_0, &cfg));
    CHECK(i2c_driver_install(I2C_NUM_0, I2C_MODE_MASTER, 0, 0, 0));
    return true;
}

static bool sensors_test(void)
{
    uint8_t reg = 0, temp[2];
    CHECK(i2c_master_write_read_device(I2C_NUM_0, 0x48, &reg, 1, temp, 2, pdMS_TO_TICKS(100)));
    printf("TMP102 %02x %02x\n", temp[0], temp[1]);
    reg = 0x75;
    uint8_t identity;
    CHECK(i2c_master_write_read_device(I2C_NUM_0, 0x68, &reg, 1, &identity, 1, pdMS_TO_TICKS(100)));
    printf("MPU6050 %02x\n", identity);
    return temp[0] == 0x19 && temp[1] == 0 && identity == 0x68;
}

static bool oled_test(void)
{
    const uint8_t commands[] = {0x00, 0xae, 0x20, 0x00, 0x21, 0, 127, 0x22, 0, 7, 0xa6, 0xaf};
    CHECK(i2c_master_write_to_device(I2C_NUM_0, 0x3c, commands, sizeof(commands), pdMS_TO_TICKS(100)));
    uint8_t row[17] = {0x40};
    memset(row + 1, 0xa5, 16);
    CHECK(i2c_master_write_to_device(I2C_NUM_0, 0x3c, row, sizeof(row), pdMS_TO_TICKS(100)));
    return true;
}

static bool tft_send(spi_device_handle_t device, int dc, const uint8_t *data, size_t len)
{
    CHECK(gpio_set_level(GPIO_NUM_14, dc));
    spi_transaction_t tx = {.length = len * 8, .tx_buffer = data};
    CHECK(spi_device_polling_transmit(device, &tx));
    return true;
}

static bool tft_test(void)
{
    CHECK(gpio_reset_pin(GPIO_NUM_14));
    CHECK(gpio_set_direction(GPIO_NUM_14, GPIO_MODE_OUTPUT));
    spi_bus_config_t bus = {
        .mosi_io_num = 11, .miso_io_num = -1, .sclk_io_num = 10,
        .quadwp_io_num = -1, .quadhd_io_num = -1,
        .data4_io_num = -1, .data5_io_num = -1, .data6_io_num = -1, .data7_io_num = -1
    };
    CHECK(spi_bus_initialize(SPI2_HOST, &bus, SPI_DMA_DISABLED));
    spi_device_interface_config_t cfg = {
        .clock_speed_hz = 1000000, .mode = 0, .spics_io_num = 13,
        .queue_size = 1, .flags = SPI_DEVICE_HALFDUPLEX
    };
    spi_device_handle_t device;
    CHECK(spi_bus_add_device(SPI2_HOST, &cfg, &device));
    const uint8_t wake[] = {0x11}, on[] = {0x29}, format[] = {0x3a}, rgb565[] = {0x55};
    const uint8_t caset[] = {0x2a}, raset[] = {0x2b}, window[] = {0, 0, 0, 1}, ramwr[] = {0x2c};
    const uint8_t pixels[] = {0xf8, 0x00, 0x07, 0xe0, 0x00, 0x1f, 0xff, 0xff};
    return tft_send(device, 0, wake, sizeof(wake))
        && tft_send(device, 0, on, sizeof(on))
        && tft_send(device, 0, format, sizeof(format))
        && tft_send(device, 1, rgb565, sizeof(rgb565))
        && tft_send(device, 0, caset, sizeof(caset))
        && tft_send(device, 1, window, sizeof(window))
        && tft_send(device, 0, raset, sizeof(raset))
        && tft_send(device, 1, window, sizeof(window))
        && tft_send(device, 0, ramwr, sizeof(ramwr))
        && tft_send(device, 1, pixels, sizeof(pixels));
}

static bool adc_test(void)
{
    adc_oneshot_unit_handle_t unit;
    adc_oneshot_unit_init_cfg_t cfg = {.unit_id = ADC_UNIT_1};
    CHECK(adc_oneshot_new_unit(&cfg, &unit));
    adc_oneshot_chan_cfg_t channel = {.bitwidth = ADC_BITWIDTH_12, .atten = ADC_ATTEN_DB_12};
    CHECK(adc_oneshot_config_channel(unit, ADC_CHANNEL_0, &channel));
    int raw;
    CHECK(adc_oneshot_read(unit, ADC_CHANNEL_0, &raw));
    printf("ADC_RAW %d\n", raw);
    CHECK(adc_oneshot_del_unit(unit));
    return raw >= 2040 && raw <= 2056;
}

static bool uart_test(void)
{
    uart_config_t config = {
        .baud_rate = 115200, .data_bits = UART_DATA_8_BITS,
        .parity = UART_PARITY_DISABLE, .stop_bits = UART_STOP_BITS_1,
        .flow_ctrl = UART_HW_FLOWCTRL_DISABLE, .source_clk = UART_SCLK_DEFAULT
    };
    CHECK(uart_param_config(UART_NUM_1, &config));
    CHECK(uart_set_pin(UART_NUM_1, 40, 41, UART_PIN_NO_CHANGE, UART_PIN_NO_CHANGE));
    CHECK(uart_driver_install(UART_NUM_1, 256, 0, 0, NULL, 0));
    const uint8_t sent[] = {0x50, 0x4e, 0x00, 0xa5, 0xff};
    uint8_t received[sizeof(sent)] = {0};
    if (uart_write_bytes(UART_NUM_1, sent, sizeof(sent)) != sizeof(sent)) return false;
    CHECK(uart_wait_tx_done(UART_NUM_1, pdMS_TO_TICKS(100)));
    int n = uart_read_bytes(UART_NUM_1, received, sizeof(received), pdMS_TO_TICKS(100));
    return n == sizeof(sent) && memcmp(sent, received, sizeof(sent)) == 0;
}

static bool audio_tx_test(void)
{
    i2s_chan_handle_t tx = NULL;
    i2s_chan_config_t channel = I2S_CHANNEL_DEFAULT_CONFIG(I2S_NUM_0, I2S_ROLE_MASTER);
    channel.dma_desc_num = 4;
    channel.dma_frame_num = 128;
    CHECK(i2s_new_channel(&channel, &tx, NULL));
    i2s_std_config_t config = {
        .clk_cfg = I2S_STD_CLK_DEFAULT_CONFIG(16000),
        .slot_cfg = I2S_STD_PHILIPS_SLOT_DEFAULT_CONFIG(I2S_DATA_BIT_WIDTH_16BIT, I2S_SLOT_MODE_STEREO),
        .gpio_cfg = {
            .mclk = I2S_GPIO_UNUSED, .bclk = 42, .ws = 2,
            .dout = 47, .din = I2S_GPIO_UNUSED
        }
    };
    CHECK(i2s_channel_init_std_mode(tx, &config));
    int16_t output[256];
    for (int i = 0; i < 128; ++i) {
        int16_t value = (i % 32 < 16) ? 12000 : -12000;
        output[2*i] = output[2*i+1] = value;
    }
    size_t loaded = 0;
    CHECK(i2s_channel_preload_data(tx, output, sizeof(output), &loaded));
    printf("AUDIO_TX_PRELOAD %u\n", (unsigned)loaded);
    CHECK(i2s_channel_enable(tx));
    bool ok = loaded == sizeof(output);
    for (int chunk = 0; chunk < 4; ++chunk) {
        size_t written = 0;
        esp_err_t err = i2s_channel_write(tx, output, sizeof(output), &written, 100);
        printf("AUDIO_TX %d %s %u\n", chunk, esp_err_to_name(err), (unsigned)written);
        if (err != ESP_OK || written != sizeof(output)) ok = false;
    }
    vTaskDelay(pdMS_TO_TICKS(32));
    CHECK(i2s_channel_disable(tx));
    CHECK(i2s_del_channel(tx));
    return ok;
}

static bool audio_rx_test(void)
{
    i2s_chan_handle_t rx = NULL;
    i2s_chan_config_t channel = I2S_CHANNEL_DEFAULT_CONFIG(I2S_NUM_1, I2S_ROLE_MASTER);
    channel.dma_desc_num = 4;
    channel.dma_frame_num = 128;
    CHECK(i2s_new_channel(&channel, NULL, &rx));
    i2s_std_config_t config = {
        .clk_cfg = I2S_STD_CLK_DEFAULT_CONFIG(16000),
        .slot_cfg = I2S_STD_PHILIPS_SLOT_DEFAULT_CONFIG(I2S_DATA_BIT_WIDTH_16BIT, I2S_SLOT_MODE_STEREO),
        .gpio_cfg = {
            .mclk = I2S_GPIO_UNUSED, .bclk = 12, .ws = 35,
            .dout = I2S_GPIO_UNUSED, .din = 48
        }
    };
    CHECK(i2s_channel_init_std_mode(rx, &config));
    puts("AUDIO_RX_READY");
    fflush(stdout);
    CHECK(i2s_channel_enable(rx));
    bool matched = false;
    for (int chunk = 0; chunk < 6; ++chunk) {
        int16_t input[256] = {0};
        size_t received = 0;
        esp_err_t err = i2s_channel_read(rx, input, sizeof(input), &received, 100);
        printf("AUDIO_RX %d %s %u\n", chunk, esp_err_to_name(err), (unsigned)received);
        if (err == ESP_OK) {
            for (size_t i = 0; i + 1 < received / sizeof(int16_t); i += 2) {
                if (input[i] == 4321 && input[i+1] == -2345) matched = true;
            }
        }
        if (matched) break;
    }
    CHECK(i2s_channel_disable(rx));
    CHECK(i2s_del_channel(rx));
    return matched;
}

void app_main(void)
{
    puts("SUITE_START");
    result("distance", distance_test());
    result("button", button_test());
    result("pwm", pwm_test());
    bool bus_ok = i2c_init();
    result("i2c_sensors", bus_ok && sensors_test());
    result("oled", bus_ok && oled_test());
    result("tft", tft_test());
    result("adc", adc_test());
    result("uart", uart_test());
    bool audio_tx = audio_tx_test();
    result("audio_tx", audio_tx);
    bool audio_rx = audio_rx_test();
    result("audio_rx", audio_rx);
    result("i2s", audio_tx && audio_rx);
    puts("SUITE_DONE");
    fflush(stdout);
    for (;;) vTaskDelay(pdMS_TO_TICKS(1000));
}
