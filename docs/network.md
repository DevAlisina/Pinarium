# Virtual radio

The network API attaches an isolated simulated radio environment to the selected guest. Rust calls Session::network(Request, data), C calls pn_network, and Java calls network(requestJson[, firmwareElf]). The network does not use an Android radio, host socket relay or NAT.

| op | Arguments | Result |
| --- | --- | --- |
| wifi-ap | ssid, channel (1–13), optional passphrase (8–63 UTF-8 bytes), optional epoch_s | Configure virtual access point |
| ble-enable | full_controller (default false), firmware ELF in the binary argument | Enable BLE before boot |
| ble-status | — | enabled, pending_commands |
| ble-command | command | Submit backend virtual peer command |
| ble-logs | — | Drain up to 1024 retained log lines |

BLE hook mode requires the application's matching ELF with symbols supported by the emulator backend. ESP32-C3 additionally supports the backend's full virtual controller mode. Compatibility depends on the guest's framework and controller implementation. Commands use the pinned emulator's virtual BLE peer protocol. A guest reboot retains the virtual network according to the backend lifecycle.

```java
session.network("{\"op\":\"wifi-ap\",\"ssid\":\"Pinarium\",\"channel\":6}");
session.network("{\"op\":\"ble-enable\"}", applicationElf);
session.boot();
```

The capabilities object reports virtual_radio support. CAN/TWAI is not exposed by the current backend integration.
