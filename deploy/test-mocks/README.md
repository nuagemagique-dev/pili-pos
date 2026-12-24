# Homelab test bench: fake printer and fake card terminal

Two mocks of the repository in containers, for a test till on the LAN (the
Sunmi D3 PRO of the bench): `pos-printer-mock` (an Epson on raw TCP 9100) and
`pos-eft-mock` (a CCV terminal speaking OPI). LAN only: no tunnel route, never
on a production server. Their jobs and payments live in memory and are lost
when a container restarts.

```bash
docker compose up -d --build      # from this folder
```

| Port | What | pos.json / browser |
|------|------|--------------------|
| 9100 | printer, raw ESC/POS | `"printer_address": "<host>:9100"` |
| 9143 | printer, ESC/POS over TLS (the till finds it) | same `printer_address` |
| 9180 | printer, printed jobs as text | `http://<host>:9180/` |
| 19410 | terminal, OPI channel 0 | see below |
| 19400 | terminal, control page and API | `http://<host>:19400/`, `POST /mock/next` |

```json
"payment_terminal": {"kind": "ccv_opi", "address": "<host>:19410", "device_port": 4102,
                     "accept_unvalidated_driver": true}
```

OPI rather than an HTTP kind: the cloud kinds accept plain `http://` only to
the loopback (they carry an API key), OPI is raw TCP on the LAN like the real
CCV terminal. The mock prints the customer receipt by connecting back to the
peer it sees on `device_port`; behind Docker's NAT that may not be the till,
which only loses that receipt.
