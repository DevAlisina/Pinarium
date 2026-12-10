#include <stdio.h>
#include <stdint.h>
#include "driver/gpio.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"

#if CONFIG_IDF_TARGET_ESP32
#define STATUS_GPIO GPIO_NUM_18
#else
#define STATUS_GPIO GPIO_NUM_6
#endif

void app_main(void) {
    gpio_reset_pin(GPIO_NUM_4);
    gpio_reset_pin(GPIO_NUM_5);
    gpio_reset_pin(STATUS_GPIO);
    gpio_set_direction(GPIO_NUM_4, GPIO_MODE_OUTPUT);
    gpio_set_direction(GPIO_NUM_5, GPIO_MODE_INPUT);
    gpio_set_direction(STATUS_GPIO, GPIO_MODE_OUTPUT);
    gpio_set_level(GPIO_NUM_4, 0);
    int64_t settle = esp_timer_get_time() + 5;
    while (esp_timer_get_time() < settle) {}
    gpio_set_level(GPIO_NUM_4, 1);
    int64_t trigger_start = esp_timer_get_time();
    while (esp_timer_get_time() - trigger_start < 20) {}
    gpio_set_level(GPIO_NUM_4, 0);
    int64_t timeout = esp_timer_get_time() + 30000;
    while (!gpio_get_level(GPIO_NUM_5) && esp_timer_get_time() < timeout) {}
    int64_t start = esp_timer_get_time();
    if (gpio_get_level(GPIO_NUM_5)) {
        while (gpio_get_level(GPIO_NUM_5) && esp_timer_get_time() < timeout) {}
        int64_t elapsed = esp_timer_get_time() - start;
        if (elapsed >= 2700 && elapsed <= 3150) {
            gpio_set_level(STATUS_GPIO, 1);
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
