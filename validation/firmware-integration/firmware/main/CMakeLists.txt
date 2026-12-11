idf_component_register(SRCS "main.c" INCLUDE_DIRS "." REQUIRES
    driver esp_timer esp_driver_gpio esp_driver_ledc esp_driver_i2c
    esp_driver_spi esp_driver_uart esp_driver_i2s esp_adc)
