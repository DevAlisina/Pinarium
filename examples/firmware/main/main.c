#include <stdio.h>
#include <stdint.h>
#include "driver/gpio.h"
#include "esp_timer.h"
#include "esp_rom_sys.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

void app_main(void) {
    gpio_reset_pin(GPIO_NUM_4);
    gpio_reset_pin(GPIO_NUM_5);
    gpio_reset_pin(GPIO_NUM_6);
    gpio_set_direction(GPIO_NUM_4, GPIO_MODE_OUTPUT);
    gpio_set_direction(GPIO_NUM_5, GPIO_MODE_INPUT);
    gpio_set_direction(GPIO_NUM_6, GPIO_MODE_OUTPUT);
    gpio_set_level(GPIO_NUM_4, 0);
    esp_rom_delay_us(5);
    gpio_set_level(GPIO_NUM_4, 1);
    esp_rom_delay_us(12);
    gpio_set_level(GPIO_NUM_4, 0);
    int64_t timeout = esp_timer_get_time() + 30000;
    while (!gpio_get_level(GPIO_NUM_5) && esp_timer_get_time() < timeout) {}
    int64_t start = esp_timer_get_time();
    if (gpio_get_level(GPIO_NUM_5)) {
        while (gpio_get_level(GPIO_NUM_5) && esp_timer_get_time() < timeout) {}
        int64_t elapsed = esp_timer_get_time() - start;
        if (elapsed >= 2700 && elapsed <= 3150) {
            gpio_set_level(GPIO_NUM_6, 1);
            puts("PINARIUM_ECHO_OK");
        } else {
            printf("PINARIUM_ECHO_BAD %lld\n", (long long)elapsed);
        }
    } else {
        puts("PINARIUM_ECHO_TIMEOUT");
    }
    fflush(stdout);
    for (;;) vTaskDelay(pdMS_TO_TICKS(1000));
}
