# CCV terminal integration for a Belgian fiscal POS (Android + Linux, Rust engine)

Research date: 2026-10-12. Web only. Legend: [V] verified from a fetched page/spec (URL given), [I] inferred, [?] could not be verified.
Raw fetched material is in ./raw/ and ./gh/ next to this file (OpenAPI spec: raw/openapi.json).

NOTE: CCV is now owned by Fiserv (acquisition announced 2025-03-19; CCV product pages carry "CCV from Fiserv" branding). [V] https://www.ccv.eu/en/about-ccv/news/press-and-media/fiserv-acquires-ccv (via search result), https://www.finextra.com/newsarticle/45675/fiserv-acquires-ccv-to-boost-growth-across-europe

---------------------------------------------------------------------------------------------------
## 0. The big picture: CCV offers exactly three ECR paths

| Path | Who talks to whom | Network | Public docs? |
|---|---|---|---|
| A. Payment API method `terminal` (cloud) | ECR -> HTTPS -> CCV cloud (api.psp.ccv.eu) -> terminal | Internet needed on ECR AND terminal. Terminal is woken by the cashier's browser (LAN ip:port) or by "cloud wake-up" | Yes, fully public, no login |
| B. Android SDK "mAPI" (Java AAR) | ECR app -> LAN TCP -> terminal (OPI-NL / OPI-DE / OPI-CH) | LAN only | Docs + javadoc public. AAR download is behind HTTP Basic auth (401). Certification mandatory |
| C. Raw OPI-NL/OPI-DE XML over TCP (what mAPI wraps) | same as B, you implement the protocol yourself | LAN only | Generic OPI XML is public (several vendors). CCV's own OPI-NL spec is NOT public (NDA, [I]) |

CCV's own comparison (verbatim): "Payment API: Use the Payment API of CCV to integrate with a cloud connection." / "Terminal SDK: Use the Android SDK to integrate with a local connection between your POS and a CCV terminal." / "The API can't be used for every CCV terminal yet. CCV is working to cover all terminals." / "Almost every partners of CCV uses the SDK ... Although it is possible to use the SDK also when your POS software is running on your hardware if it runs on Android OS." / "CCV only provides an SDK for Android." / "The SDK only support terminal payment."
[V] https://developer.myccv.eu/solutions/ccv_terminals/

---------------------------------------------------------------------------------------------------
## 1. CCV Payment API, method `terminal` (Path A)

### 1.1 Base URLs and auth  [V]
Docs page https://developer.myccv.eu/documentation/payment_api/general/environments/ :

    Production | https://api.psp.ccv.eu/api/v1 | LIVE
    Test       | https://api.psp.ccv.eu/api/v1 | TEST
    "Both environments use the same base URL structure; the distinction between them is determined by the API key's configured operating mode rather than different endpoints."
    "Use an API Key with mode TEST to start your integration with CCV"

DISCREPANCY: the machine-readable OpenAPI (https://api.psp.ccv.eu/api/v1/openapi, version 2026.10.1, public, 271 KB) lists `servers: [{url: https://api.psp.ccv.eu, description: Production}, {url: https://vpos-test.jforce.be/vpos, description: Test}]`. The prose docs say same host for both. Treat api.psp.ccv.eu + `t_` key as the documented path; the jforce URL is [?].
Swagger UI: https://api.psp.ccv.eu/api/v1/doc . Human API reference: https://developer.myccv.eu/documentation/payment_api/api_reference/ (JS rendered from the openapi JSON).

Auth, https://developer.myccv.eu/documentation/payment_api/general/authentication/ [V]:
- HTTP Basic, username = API key, password empty. Example: key `t_e40a9b36f4c1fa31f512c623bb5a315696e98cea:` -> `Authorization: Basic dF9lNDBhOWIzNmY0YzFmYTMxZjUxMmM2MjNiYjVhMzE1Njk2ZTk4Y2VhOg==`
- Key prefix: `t_` = TEST (simulated), `l_` = LIVE. Separate key per environment.
- Entry modes ECOM vs INSTORE (derived from API key; `entryMode` "ecom"|"instore" shows in Transaction).
- Keys may expire: response header `X-ApiKey-Expiration-Timestamp` (unix ms); expired => HTTP 401.
- Glossary warning (verbatim): "An API key may, for security reasons, never be stored on a local device in the shop" https://developer.myccv.eu/documentation/glossary/  => a store-side POS holding the key conflicts with CCV's rule; you need your own backend (tsb-service) to hold the key and proxy. [V quote, I consequence]
- Content-Type application/json, UTF-8, HTTPS only (http gets 301). Optional `Trace-ID` header. https://developer.myccv.eu/documentation/payment_api/general/communication/

### 1.2 Create a terminal payment  [V]
Source: https://developer.myccv.eu/documentation/payment_api/online_payments/payment_methods/terminal/

Verbatim intro: "Terminal is a payment method that lets you initiate a transaction on your CCV Terminal through the cloud." / "Terminal is limited to to countries that have access to CCV Terminals. A CCV Terminal is required." (Capability table: Shopper Country "Selected few"; Sale yes, Refund yes, Authorise/Capture yes; Void, Token Vault, Mandates no.)
Guidelines (verbatim): "Create a payment with the payment method set to terminal and use a webhook or notification. This wil initiate the payment on the CCV Terminal. The customer can then pay by using the CCV Terminal. You can redirect the customer to the payUrl to show the progress and status of the payment on the payUrl, or you can wait for the notification to receive updates so you can display them yourself. When CCV receives the payment confirmation from the CCV Terminal, the payment becomes successful. If you used a webhook or notification, CCV will inform you about the change. Alternatively, you can also query they payment status on regular intervals."

Request `POST https://api.psp.ccv.eu/api/v1/payment` (verbatim example from the page):

    {
        "amount": 9.99,
        "currency": "eur",
        "method": "terminal",
        "returnUrl": "https://shop/return?order=123456",
        "webhookUrl": "https://shop/payhook?order=123456",
        "merchantOrderReference": "123456",
        "description": "Order 123456",
        "language": "eng",
        "details" : {
            "port" : 6235,
            "managementSystemId" : "000103030",
            "ip" : "127.0.0.1",
            "terminalId" : "1234536",
            "accessProtocol" : "OPI_NL",
            "operatingEnvironment" : "ATTENDED",
            "merchantLanguage" : "NLD",
            "supportPartialApproval" : true,
            "acquirerDiscretionaryData" : "01",
            "cardCircuitCollection" : [ "SODX", "EDRD", "PAYF" ]
          }
    }

Response (verbatim):

    {
      "amount": 9.99,
      "created": 1776151734603,
      "currency": "eur",
      "description": "Order 123456",
      "details": {
        "operatingEnvironment": "ATTENDED",
        "port": 6235,
        "managementSystemId": "1234567",
        "ip": "188.165.118.154",
        "terminalId": "1234567",
        "wakeUpType": "CLOUD_CONNECT",
        "merchantLanguage": "ita",
        "accessProtocol": "OPI_NL"
      },
      "language": "ita",
      "lastUpdate": 1776151734603,
      "merchantOrderReference": "123456",
      "method": "terminal",
      "payUrl": "https://onlinepayments.ccv.eu/terminal/poll?reference=TL260414072854599CB87E19B.3",
      "reference": "TL260414072854599CB87E19B.3",
      "returnUrl": "https://shop/return?order=123456",
      "status": "pending",
      "type": "sale"
    }

Reference format: terminal payments start with `TL` (regex in openapi: `^(I|C|P|T|S|B|L|V|TL|PC|K|GF|SP|A|GP|WE)\d{15}\w{8}\.\w`).

`details` field definitions, taken from the OpenAPI schema (PaymentRequestDetails / TransactionDetails) [V] https://api.psp.ccv.eu/api/v1/openapi :
- terminalId (string): "The terminal ID as assigned by CCV" (SoftPOS, Terminal)
- managementSystemId (string, max 50): "The management system ID of this terminal as assigned by CCV"
- accessProtocol (string, max 20): "The communication protocol between the terminal and access server". Doc examples: OPI_NL (task brief also says OPI_DE; the SDK TerminalType enum has OPI_NL, OPI_DE, OPI_CH).
- ip (string, max 50): "The browser accessible IP of the terminal for initiating the wake up"
- port (int 1..65535): "The browser accessible port of the terminal's socket handling HTTP calls"
- operatingEnvironment: enum SEMI_UNATTENDED (default) | ATTENDED. "Only ATTENDED is supported for payments of type authorise."
- merchantLanguage: ISO 639-2/T 3-letter (nld, fra, eng, deu, ...). "Required when the operating environment is ATTENDED." (language of the "intermediate page")
- supportPartialApproval (bool, default false)
- acquirerDiscretionaryData (string, max 20): "a code to indicate which type of vouchers are allowed ... The types are these from the OPI Specification."
- cardCircuitCollection (string[]): "The collection of Card Circuits allowed for this transaction. These represent the OPI Card Circuits."
- wakeUpType: appears in the response ("CLOUD_CONNECT"); not in the schema. Test-doc mentions "browser wake-up" vs "cloud wake-up" (see 1.4).

### 1.3 What do ip / port mean, does CCV cloud reach a LAN terminal?  [V + I]
- Architecture page (verbatim): "The Payment API of CCV is accessible with a cloud communication over the internet. You connect with the Payment Platform of CCV to use every payment solution to keep it simple. There is no direct communication necessary between your POS application and a CCV terminal in a local network." https://developer.myccv.eu/documentation/payment_api/
- The glossary defines "TAS: Terminal Access Server. Psp component transporting payments to multiple PINpads in a secure way." and "CCC: CCV Cloud Connection. PSP solution giving access to attended or semi unattended Payment Terminal in a secure way". https://developer.myccv.eu/documentation/glossary/
- `ip` is "browser accessible", `port` is the terminal's "socket handling HTTP calls", the response carries a `payUrl` ".../terminal/poll?reference=..." and `merchantLanguage` is for "the intermediate page ... displayed in ATTENDED operating environments". [V] => In the browser wake-up mode, the cashier's browser opens payUrl (CCV intermediate page), and that page, running in the browser on the store LAN, sends an HTTP call to the terminal at ip:port to wake it. The terminal then opens an outbound connection to CCV TAS and runs OPI over it. [I, consistent with the docs but the sequence is not spelled out in public docs]
- Cloud wake-up (`wakeUpType: CLOUD_CONNECT`): test docs say "management system id: 08000000002 or 08900000002 for browser wake-up, random for cloud wake-up". Then the terminal keeps a permanent outbound link to CCV and ip/port are not used to wake it. [V statement of the two modes, I for mechanics]. The response example shows ip "188.165.118.154" (a public IP) with port 6235 and CLOUD_CONNECT.
- No CCV "agent" on the ECR side is mentioned anywhere in the public Payment API docs [V by absence]. The ECR needs only HTTPS to api.psp.ccv.eu (+ a public HTTPS 443 endpoint if using webhook/notifications; polling avoids this). The terminal needs internet.
- Public docs do NOT list which terminal models support the API: "Important: This API doesn't support all CCV terminals yet. Please get in touch with CCV to find out if your POS application can use this API." https://developer.myccv.eu/documentation/payment_api/ ; an Odoo vendor says it works with "CCV Smart, Mobile, Compact, SoftPOS, and all future models registered on CCV Cloud" (vendor marketing, [V that the claim exists], [?] truth) https://apps.odoo.com/apps/modules/17.0/cr_pos_ccv_payment (it polls every 2 s and exposes approval code, card brand, last 4 digits, entry method).

### 1.4 Simulated terminal and test amounts  [V]
https://developer.myccv.eu/documentation/payment_api/online_payments/developer_resources/payment_testing/ "Method Terminal":

    A simulated terminal is available to test your integration with a test api key:
    dns: ${terminal.sim.dns}   ip: ${terminal.sim.ip}   port: ${terminal.sim.port}   (placeholders are unfilled in the public page: ask CCV)
    terminal id: random
    management system id: 08000000002 or 08900000002 for browser wake-up, random for cloud wake-up
    access protocol: OPI_NL
    operatingEnvironment: SEMI_UNATTENDED or ATTENDED
    merchantLanguage: ENG, NLD, FRA, DEU

Amount -> simulator response -> status: 4 -> error TERMINAL_ALREADY_IN_USE (HTTP 500) -> failed/rejected; 5 -> failure -> failed/processing_error; 8 -> unknown -> manualintervention; 9 -> success after 10 s; 10 -> failure after 10 s -> failed; 11 -> unknown after 10 s -> manualintervention; 12 -> success with no callback -> success after status update; 13 -> success after VPOS status check; 14 -> success after multiple status checks; 15 -> success after 10 s and not responding to abort; 16 -> failed after 10 s and not responding to abort; 17 -> success after 10 s if no abort, failed after 10 s if abort; 18 -> error MISSING_QUERY_STRING_URL_PARAMETER (400); other -> success.

### 1.5 Reading the final status  [V]
Two ways, both documented:
1. Poll `GET https://api.psp.ccv.eu/api/v1/transaction?reference=<ref>` (also `GET /api/v1/transaction/{reference}`, optional `includeRelatedTransactions=true`; `?merchantOrderReference=...` returns a JSON ARRAY). https://developer.myccv.eu/documentation/payment_api/online_payments/basic_operations/payment_status/
   Doc: "A payment starts with status pending and finally becomes success or failed. In the case an unexpected situation occurs, status manualintervention is assigned to the payment. Contact the helpdesk with the payment reference in that cases."
2. Webhook: CCV POSTs `{"id": "<reference>"}` (Content-Type application/json) to your https:443 URL (per-transaction `webhookUrl` overrides the merchant default). It carries NO status; you must call GET /transaction. 2xx expected, no redirects followed, up to 10 retries with growing intervals, no localhost, only https on port 443, HTTP/2 without Content-Length. https://developer.myccv.eu/documentation/payment_api/general/webhooks/
   Or Notifications (request `notificationRequests: [{eventType, notificationUrl}]`): richer payload incl. `eventType`, `eventTimestamp`, `order`, `attempt`, StatusChanged adds `newStatus`, `failureCode`; event `TerminalMessageUpdate` adds `message` (e.g. "Payment in progress") and `messageOrderNumber` for cashier display. ECDSA P-256 signature header, keys at GET /api/v1/notifications/jwk. https://developer.myccv.eu/documentation/payment_api/general/notifications/

Status enum (openapi Transaction.status): `pending`, `success`, `failed`, `manualintervention`.
Types: sale, refund, token, authorise, capture, credit, validate, reversal, vault_store, vault_usage, auto_refund, release, chargeback, chargeback_reversal, collection, disbursement.
failureCode enum (openapi): expired, processing_error, invalid_config, cancelled, unsufficient_balance, fraud_detected, rejected, unknown_reference, refund_limit, unsupported_currency, card_refused, insufficient_funds, qr_failed, vault_token_expired, amount_limit_exceeded, bad_credentials, authentication_failed, duplicate_request, original_transaction_archived, vault_token_erased, soft_declined, authorisation_expired, capture_limit. Plus `cancelledBy`: merchant | customer | system.
Error JSON: `{type: input_error|process_error|unexpected_error, message, field, fields[], reference, failureCode, transactionReference, balance}`; HTTP 400/401/404/415/500/504. A 504 / timeout carries `transactionReference` to query. https://developer.myccv.eu/documentation/payment_api/general/error_handling/
Other fields: created, lastUpdate, statusFinalDate (epoch ms), methodTransactionId, entryMode, originalReference (refunds), cancelUrl.

### 1.6 Terminal result fields (card brand etc.)  [V schema, ? values]
Transaction.details (TransactionDetails) fields applicable to Terminal, from openapi:
- `cardCircuit` (string): "The OPI Card Circuit for the merchant is an escaped JSON string." (Terminal, SoftPOS). The value format for Bancontact is [?]; mAPI's CardCircuit enum (javadoc) has no BCMC/Bancontact constant (has MAESTRO, MAES, MASTER_CARD, VISA, VPAY, AMEX, JCB, DINERS, CUP, DANKORT, SODX, EDRD, PAYF, UNKNOWN, OTHER ...) https://developer.myccv.eu/reference/mapi/eu/ccvlab/mapi/core/payment/CardCircuit.html . Expect the raw OPI string from the terminal; you must log real Belgian sample responses to learn the Bancontact label. [I]
- `brand` (bcmc|visa|mastercard|maestro|amex): documented as "only available for transactions with payment method card, applepay, softpos or vault. Note BCMC represents Bancontact." => NOT for method terminal. [V]
- `maskedPan` is listed for "Card, Landing Page, Apple Pay, Google Pay" => NOT terminal. [V]
- Terminal-specific: `merchantReceipt`, `customerReceipt`, `journalReceipt` ("escaped JSON string ... can be parsed to a JSON array"), `eJournal` ("escaped JSON string. The content can be parsed into a XML"), `receiptData`, `askMerchantSignature`, `askCustomerSignature`, `askCustomerIdentification`, `printCustomerReceipt`, `approvedAmount` (only with supportPartialApproval), plus `acquirer`, `acquirerResponseCode`, `acquirerResponseCodeDescription` (listed for Card, SoftPOS, PayPal, not Terminal), `terminalId`, `managementSystemId`, `accessProtocol`, `ip`, `port`, `operatingEnvironment`, `merchantLanguage`.
- Consequence for a fiscal POS: card scheme and masked PAN must be parsed out of `customerReceipt`/`merchantReceipt` text and/or `cardCircuit`; the PSP does not give a structured Bancontact flag for terminal payments. [I]
The anchor "parsing-the-receipts" is referenced by the openapi but the page https://developer.myccv.eu/documentation/payment_api/api_reference/payment/ returns 404 now, so the receipt JSON layout is [?].

### 1.7 Refunds  [V]
`POST /api/v1/refund`. Two modes (verbatim from the terminal page):
- With original reference: `curl --basic --user apikey: -H "Content-Type: application/json" --data '{"reference": "TL260414072854599CB87E19B.4", "merchantOrderReference" : "123456"}' https://api.psp.ccv.eu/api/v1/refund` ("all the details from the original payment are used for the refund")
- Without original reference ("The refund will be processed as a new terminal payment, but with the type refund"):

      {"method": "TERMINAL","currency": "EUR","amount": 100.43,"language": "ENG","merchantOrderReference" : "123456",
       "details": {"terminalId": "1234567","managementSystemId": "1234567","accessProtocol": "OPI_NL","ip": "192.168.1.154","port": "6235","operatingEnvironment": "ATTENDED","merchantLanguage": "ita"},
       "returnUrl" : "https://yourshop.com"}

Refund restrictions: original must be sale or capture; partial refunds allowed. https://developer.myccv.eu/documentation/payment_api/online_payments/basic_operations/refund/

### 1.8 Abort / cancel a pending terminal payment  [V]
`POST /api/v1/cancel?reference=<ref>` ("Cancels a payment that is still in progress"); the transaction object exposes `cancelUrl` when cancel is possible. "Methods supporting cancel: Card, LandingPage, BankTransfer, Terminal". "A cancellation is only possible up to a certain point in the payment flow. If the cancel is sent after this point it is rejected. A rejected cancel has no effect on the payment process." https://developer.myccv.eu/documentation/payment_api/online_payments/basic_operations/cancel_payment/ ; simulator amounts 15-17 simulate a terminal that ignores the abort. Certification (F1A) expects "ECR/POS reports a failing transaction and transaction is not booked".

### 1.9 Idempotency  [V]
Header `Idempotency-Reference` (max 50 chars, UUID recommended) on payment/capture/refund/reversal. Identical request = same result, no new transaction; differences with same key = input error; expires after 24 h. For payment the match fields are transactionType, method, brand, amount, currency, issuer, storeInVault. https://developer.myccv.eu/documentation/payment_api/general/idempotency/ . Note: two genuine identical-amount payments within 24 h need distinct keys. Duplicate guard on the terminal side: error TERMINAL_ALREADY_IN_USE (simulator amount 4).

### 1.10 Belgium / Bancontact on `terminal`
- Terminal method scoped to "countries that have access to CCV Terminals" (CCV operates NL, BE, DE, CH). No Belgium-specific statement. [V]
- Bancontact is an acquiring/scheme matter on the terminal (CCV BE terminals accept Bancontact, see section 4). Payment API Bancontact docs are for ecom (QR/Mobile/WIP). https://developer.myccv.eu/documentation/payment_api/online_payments/payment_methods/bancontact/
- Test cards table includes "Bancontact - Maestro co-branded / Mastercard co-branded / Visa co-branded" (brand `bcmc`) but those are for method card. https://developer.myccv.eu/documentation/payment_api/online_payments/developer_resources/test_cards/
- Latency/robustness caveats for a restaurant POS: cloud path needs internet on both devices, depends on CCV availability, and is not offline tolerant. [I]

---------------------------------------------------------------------------------------------------
## 2. OPI (Open Payment Initiative) over TCP (Path C, and what mAPI speaks)

### 2.1 Variants CCV speaks  [V]
mAPI TerminalType enum: OPI_NL, OPI_DE, OPI_CH (older ATTENDED_/UNATTENDED_ variants deprecated since 1.32). "For EP 2 (support OPI-CH) there are no major differences with OPI-NL." https://developer.myccv.eu/reference/mapi/eu/ccvlab/mapi/core/terminal/ExternalTerminal.TerminalType.html , https://developer.myccv.eu/documentation/android_sdk/general/ep2/
Ports and sockets, verbatim from https://developer.myccv.eu/documentation/android_sdk/basic_operations/make_a_payment/ :

    .port(terminalPort) // 4100 for OPI-NL & 20002 for OPI-DE
    .compatibilityPort(compatibilityPort) // 4102 for OPI-NL & 20007 for OPI-DE
    .socketMode(socketMode) // Dual-Socket for OPI-NL & Single-Socket for OPI-DE & OPI-NL

and javadoc: `Mode: "Dual-Socket only used for OPI-NL / Single-Socket used for OPI-DE and OPI-NL"`. Also: "Android terminals (IM30/A920/A77) use 127.0.0.1" as terminal IP (POS app on the same Android terminal). https://developer.myccv.eu/documentation/android_sdk/general/getting-started/
CCV Germany card readers (Mobile Premium / Base Next): "OPI - Port 20002 (TCP/IP)" predefined. https://help.unzer.com/en/support/solutions/articles/79000147666-ccv-setting-up-your-pos-integration
Which flavour Belgian CCV terminals run: [?] not documented publicly. The CCV Payment API test terminal uses OPI_NL; CCV BE page says "Dankzij het ZVT- of O.P.I-kassaprotocol ..." (see 4). Best guess: OPI-NL (4100/4102) for BE. [I]

### 2.2 Who connects to whom (dual socket, OPI-NL)  [V + I]
Generic OPI (Diebold Nixdorf/Aevi spec, public PDF http://www.sebeto.com/intranet/ftpscambio/BuonoChiaro/Aevi%20Pay-OPI-Interface%201.16.pdf , Italian profile of OPI) section 2.2, verbatim:
- "Main channel (channel 0) is dedicated for request message from Till SW to EFTPOS ... Main channel is being opened by TILL SW and has to be also closed by TILL SW once the Card/Service Request has been carried out."
- "In the auxiliary channel (channel 1) the Device Request, from EFTPOS to Till SW, is transmitted. ... This channel is being opened and closed by the EFTPOS. ... The channel 1 shall only be open if the channel 0 is open."
So: ECR = TCP client to terminal:4100 (channel 0); ECR = TCP SERVER on its own port 4102 (channel 1), terminal connects back to it to push DeviceRequest (display text, printing). Corroborated by Oracle OSCAR CCV docs: "CCVPOS engine port ... Default = 4100", "Register port ... Default = 4102" https://docs.oracle.com/cd/E67482_01/oscar/pdf/45/OnlineHelp_45/DvCCVpos.html and for CCV ITS "Device request port ... default = 4102 ... Port of the (internal) device service the terminal uses to connect for device requests." https://docs.oracle.com/cd/E67482_01/oscar/pdf/4560/OnlineHelp_4560/DvCCVITS.html . 
Implication: the ECR must be reachable by the terminal on the LAN at 4102 (firewall, and on Android a ServerSocket). In the mAPI "compatibilityPort" is that 4102. [I on exact semantic of mAPI field name]
OPI-DE variant (20002 / 20007) per the Kotlin lib and PHP gist runs everything over ONE connection (single socket) or with PosChannel 20002 and device channel 20007; see gist below.

### 2.3 Framing  [V]
Every XML message is preceded by a 4-byte BIG-ENDIAN unsigned length of the following XML bytes. Spec text (verbatim): "At the beginning of the actual XML message, the 4 bytes - representing the total length of the following message - are sent. The byte order used is Big Endian ... 00 00 02 CF ... The message itself does not contain (nor is sent) NULL (0x00) character." (the spec's example length counts the XML only in the sense of "following message"). Encoding: ISO-8859-1 in OPI-DE code, UTF-8 in the Italian profile; declare in the XML prolog.
Working code that confirms it:
- PHP (OPI-DE terminal port 20002): https://gist.github.com/t-oster/a1bed2bb82d566bbdb90706d521a8f83 -> `fwrite($f, pack("N", strlen($data))); fwrite($f, $data);` and read `unpack("Ni", fread($f, 4))` then that many bytes.
- Kotlin: https://github.com/AlexandrMaystruk/OPI_Terminal/blob/master/opi_core/src/main/java/com/gmail/maystruks08/opi_core/connector/ClientHandler.kt -> `writer?.write(ByteBuffer.allocate(4).putInt(messageBytes.size).array()); writer?.write(messageBytes)`.
  (ByteBuffer default is big-endian.) The Kotlin lib is MIT-less (no license in API: `license: null`), OPI-DE flavoured (ports 20002/20007 in MainActivity), last push 2021.
- Ruby (MIT): https://github.com/realbite/blix-opi (README: "the communication proceeds via two TCP sockets", options local_port / remote_host / remote_port).
Timeouts (Italian spec, generic): T1 = whole transaction, recommended 120-180 s; T3 = DeviceRequest->DeviceResponse. CCV: "Increase T2 timeout to 150 seconds" (mAPI 1.31), certification "ECR/POS uses the T2 timeout of 50 seconds correctly" (Q1B/T1A), Oracle OSCAR CCV: T1 "Should be at least 5 minutes (300000)". https://developer.myccv.eu/documentation/android_sdk/general/release-notes/ , https://developer.myccv.eu/documentation/certification/attended_terminals/connection-lost/q1b-manual-transaction-recovery/

### 2.4 Message examples
(a) Generic OPI CardPayment request (Diebold/Aevi Italian profile, note comma decimal there; OPI-NL/DE use a dot) [V document, I that CCV is identical except details]:

    <?xml version="1.0" encoding="UTF-8"?>
    <CardServiceRequest
        RequestType="CardPayment"
        ApplicationSender="TILL SW"
        WorkstationID="POS001"
        RequestID="1"
        ReferenceNumber="1" >
        <POSData>
             <POSTimeStamp>2016-01-29T11:29:00</POSTimeStamp>
             <ClerkID>cashier1</ClerkID>
             <TransactionNumber>000001</TransactionNumber>
             <POSbatch></POSbatch>
        </POSData>
        <PrivateData >
        </PrivateData>
        <TotalAmount Currency="EUR">1000,00</TotalAmount>
        <CashbackAmount>0.00</CashbackAmount>
        <CardValue></CardValue>
    </CardServiceRequest>

Field table (same PDF): RequestType M; ApplicationSender O C60 ("Till SW application designation"); WorkstationID R C32 ("ID Till SW setting the request"); RequestID R C8 ("ID of request generated by Till SW"); ReferenceNumber O C16; POSTimeStamp M ("Date and time of ECR request creation"); TotalAmount R N9.2 ("Amount of requested transaction including decimals"). CCV mAPI limits (error list): `PAYMENT_ID_INVALID` = requestId "unsigned integer with a max length of 9 characters"; `WORKSTATION_ID_INVALID` = WorkstationID "max length of 16 characters"; `MERCHANT_REFERENCE_INVALID` max 100. https://developer.myccv.eu/documentation/android_sdk/general/error-handling/ . POPID attribute (point of payment id) is optional (Kotlin CardRequest.kt has `POPID`, `ApplicationSender`, `ReferenceNumber`, `ElmeTunnelCallback`).

(b) Actual OPI-DE XML built by the Kotlin library (README, MIT-less repo): https://github.com/AlexandrMaystruk/OPI_Terminal/blob/master/README.md
    CardRequest(requestID=txId, workstationID, requestType="CardPayment", posData(posTimeStamp, usePreselectedCard=false), privateData(lastReceiptNumber), totalAmount(currency, paymentAmount)). Serialised shape (reconstructed from the data classes, [I]):

    <?xml version="1.0" encoding="utf-8"?>
    <CardServiceRequest RequestID="123" RequestType="CardPayment" WorkstationID="POS1" xmlns="http://www.nrf-arts.org/IXRetail/namespace">
      <POSdata><POSTimeStamp>2026-10-12T11:00:00</POSTimeStamp><UsePreselectedCard>false</UsePreselectedCard></POSdata>
      <PrivateData><LastReceiptNumber>42</LastReceiptNumber></PrivateData>
      <TotalAmount Currency="EUR">12.50</TotalAmount>
    </CardServiceRequest>

(c) Minimal request that works on a real OPI-DE terminal (PHP gist, verbatim):

    <CardServiceRequest RequestType="CardPayment" WorkstationID="0" RequestID="1">
       <POSdata><POSTimeStamp>2026-10-12T11:00:00+02:00</POSTimeStamp></POSdata>
       <TotalAmount>12.50</TotalAmount>
    </CardServiceRequest>
    Login first: <ServiceRequest RequestType="Login" WorkstationID="0" RequestID="0"><POSdata><POSTimeStamp>...</POSTimeStamp></POSdata></ServiceRequest>
    Success test used: response contains OverallResult="Success"; Aborted: OverallResult="Aborted".

(d) Response (Italian profile spec, 4.2) [V]:

    <CardServiceResponse RequestType="CardPayment" ApplicationSender="TILL SW" WorkstationID="POS001" RequestID="1" ReferenceNumber="1" OverallResult="Success">
      <Terminal TerminalID="832632" TerminalBatch="13" STAN="000178"/>
      <Tender>
        <TotalAmount OriginalAmount="1000,00" PaymentAmount="1000,00" CashBackAmount="0,00" DiscountAmount="0,00" Currency="EUR">1000,00</TotalAmount>
        <Authorisation AcquirerID="" CardPAN="361709*****900" PaymentToken="1234A5678B91011C" ExpiryDate="1215"
           TimeStamp="2016-01-29T13:50:56" ActionCode="" ApprovalCode="" CardCircuit="MASTERCARD" PANPrint="361709*****900"
           ResponseCode="0" ResponseComment="Approved OffLine"/>
      </Tender>
      <PrivateData></PrivateData>
    </CardServiceResponse>

CCV-OPI-DE response attributes actually parsed by the Kotlin lib (CardResponse.kt): CardServiceResponse@RequestID, RequestType, ElmeErrorCode, ElmeErrorText, OverallResult, WorkstationID; Terminal@TerminalID, STAN; Tender/TotalAmount (text) @Currency; Tender/Authorisation@ApprovalCode, AcquirerID, TimeStamp, ExpiryDate, CaptureReference, ReceiptNumber, Merchant, CardPAN, CardCircuit, AuthorisationType, ActionCode, ReturnCode; PrivateData/HashData/PANHash; PrivateData/CardHolderAuthentication; PrivateData/RebootInfo; OriginalHeader@POPID,RequestID,RequestType,OverallResult,WorkstationID. => `ElmeErrorCode`/`ElmeErrorText` and `ElmeTunnelCallback` are CCV (Elme/ApasPP) extensions. mAPI PaymentResult exposes the same: acquirerId, actionCode, approvalCode, answerCode, authorisationType, card (PaymentCard: card, expiryDate, pan, panHash, cardCircuit()), cardHolderAuthentication, merchantId, paymentSTAN, receiptNumber, returnCode, trxReferenceNumber, workstationId, cardToken, amount. https://developer.myccv.eu/reference/mapi/eu/ccvlab/mapi/core/payment/PaymentResult.html

OverallResult values (Kotlin enum + mAPI ResultState list, identical sets): Success, Failure, PartialFailure, DeviceUnavailable, Aborted, TimedOut, FormatError, ParsingError, ValidationError, MissingMandatoryData, Busy (+ Loggedout in Kotlin lib; mAPI adds client-side NoActivePayment, PaymentOnGoing, ReceiptCallFailed, PrintLastTicket, CommunicationError, PcConfigurationFailed, Unknown). https://developer.myccv.eu/documentation/android_sdk/general/result-states/ . ResultState guidance: DeviceUnavailable "retry the function after 10 seconds"; Busy "Retry every 5 seconds for a minimum of 5 times"; PrintLastTicket "Complete failure. The payment is rejected because the DeviceRequest towards Printer and/or JournalPrinter/E-Journal of the previous transaction is not answered with 'Success' in time ... Perform a TicketReprint." https://developer.myccv.eu/documentation/android_sdk/general/error-handling/

(e) DeviceRequest on channel 1 (Italian profile 6.2.1, verbatim) and the ECR's DeviceResponse:

    <DeviceRequest RequestType="Output" ApplicationSender="TILL SW" WorkstationID="POS001" TerminalID="832632" RequestID="1" SequenceID="9">
      <Output OutDeviceTarget="Printer" Immediate="true">
        <TextLine>MERCHANT RECEIPT </TextLine> ... <TextLine PaperCut="true"></TextLine>
      </Output>
    </DeviceRequest>
    Display: <Output OutDeviceTarget="CashierDisplay"><TextLine Erase="true">Text</TextLine></Output>
    Spec: "OutDeviceTarget ... ("Printer", "PrinterReceipt"). ... "PrinterReceipt" is related to customer printing and "Printer" is related to merchant printing."
    ECR reply (Kotlin lib, confirmation): <DeviceResponse RequestType="Output" ApplicationSender=.. WorkstationID=.. RequestID=.. OverallResult="Success" xmlns=... ><Output OutDeviceTarget="Printer" OutResult="Success"/></DeviceResponse>
CCV extra: "the DeviceRequest towards Printer ... of the previous transaction [must be] answered with Success in time" else next payment refused (PrintLastTicket). Printer status can be signalled via ExternalTerminal.printerStatus (Available/Unavailable/PaperEmpty/PaperLow, OPI-NL only). Receipt modes OPI-DE only: Default (DeviceRequest) / Off / ReceiptsInResponse. OPI-NL: journal receipts + E-Journal (`printJournalReceipt`, `storeEJournal` callbacks), plus signature/identification asks (`askMerchantSignature`, `askCustomerSignature`, `askCustomerIdentification`: must show to cashier at least six seconds).

(f) Abort (Italian profile 12.2; mAPI: "To stop an ongoing payment the POS will send an "AbortRequest" to the terminal. it is not guaranteed that the transaction will actually be aborted"; OPI-NL can abort on the same socket or "abortOnNewConnection"):

    <CardServiceRequest RequestType="AbortRequest" WorkstationID="POS1" RequestID="2"><POSdata><POSTimeStamp>...</POSTimeStamp></POSdata></CardServiceRequest>
    -> <CardServiceResponse RequestType="AbortRequest" ... OverallResult="Aborted"> (or Failure; then the original CardPayment response still arrives)
    Kotlin lib sends it as ServiceRequest RequestType="AbortRequest". https://developer.myccv.eu/documentation/android_sdk/basic_operations/stop_ongoing_payment/

(g) Recovery (critical for a fiscal POS): on TERMINAL_CONNECTION_LOST / RESPONSE_TIMEOUT / SOCKET_CONNECTION_ISSUE the ECR must run RepeatLastMessage (CardServiceRequest RequestType="RepeatLastMessage", compare RequestID with the original; SDK retries every 10 s up to 5 min) and then TicketReprint for receipts. CCV cert test H2A: "ECR/POS should keep a record of transaction in progress ... should not allow starting a new transaction immediately ... should perform recovery". https://developer.myccv.eu/documentation/android_sdk/basic_operations/recover_a_payment/ , https://developer.myccv.eu/documentation/certification/attended_terminals/validation/h2a-power-loss-or-closing-of-ecr-pos-during-transaction/
Other request types seen in the Kotlin lib enum: Login, Logoff, Administration, Diagnosis, StatusQuery, CardPayment, RepeatLastMessage, ReconciliationWithClosure, PaymentReversal, AbortRequest. mAPI Payment.Type: SALE, REFUND, VOID, PREAUTHORIZATION, AUTHORISE, CAPTURE, RESERVATION, FINANCIAL_ADVICE, ACCOUNT_VERIFICATION, GIFT_CARD_BALANCE... Refund via OPI: RequestType "PaymentRefund" (Italian profile 8.1) with ReferenceNumber for one-tap refund in CCV.

### 2.5 What is NOT public  [?]
CCV's OPI-NL schema/spec itself (exact XML of the NL profile, Bancontact CardCircuit string, ElmeErrorCode values, Belgian specifics) is not available without NDA ("After signing an NDA ..." appears on https://developer.myccv.eu/documentation/android_app_requirements/ for app distribution; the certification doc requires CCV involvement). Searches for an open OPI-NL PDF and for GitHub code with OPI-NL XML found only OPI-DE / Italian / Oracle profiles. Implementing raw OPI against a Belgian terminal means reverse engineering from live traces; CCV certification still applies ("Every integration that initiates payments on a terminal of CCV needs to be certified." https://developer.myccv.eu/documentation/certification/introduction/).

---------------------------------------------------------------------------------------------------
## 3. CCV Android SDK "mAPI"

- Obtaining: docs and full javadoc are public: https://developer.myccv.eu/documentation/android_sdk/general/getting-started/ , https://developer.myccv.eu/reference/mapi/ (javadoc 17, package eu.ccvlab.mapi.core.*). Download page links `/reference/mapi/api-core-1.35.aar` ("Android SDK") and `/reference/mapi/api-hardware-1.35.aar` ("Android SDK with hardware functionality ... printing, barcode-scanning"); both return `HTTP 401, www-authenticate: Basic realm="Restricted"` => requires credentials from CCV (developer account/NDA). Demo project download is also on the docs. Latest release 1.35 (July 2026). https://developer.myccv.eu/documentation/android_sdk/general/download_sdk/ , release notes https://developer.myccv.eu/documentation/android_sdk/general/release-notes/
- Third-party Android device: YES in principle. CCV: "Although it is possible to use the SDK also when your POS software is running on your hardware if it runs on Android OS." (https://developer.myccv.eu/solutions/ccv_terminals/). The SDK only needs the terminal IP, ports, protocol: `ExternalTerminal.builder().ipAddress(..).port(4100).compatibilityPort(4102).socketMode(DUAL_SOCKET).terminalType(OPI_NL).build()`; `TerminalDiscoveryService.automaticTerminalDiscovery(delegate, onlySearchForLocalTerminal=false)` scans the LAN (true = only 127.0.0.1 terminals on the same device). IP can also be read on the terminal: "Press red, green, yellow (x3) > display info > ethernet or wifi > IP info". So a Sunmi D3 Pro can drive a LAN CCV terminal; `MAPI.initialize(this)` in onCreate; Java 8 desugaring required below API 21; app must run `eu.ccv.service.ECR` intent-filter only when ON a CCV Android terminal. [V for LAN usage statement, I for Sunmi specifically: no Sunmi mention anywhere]
- The `-hardware` flavour only works on CCV/PAX terminals (printer, NFC, scanner); use the base AAR on Sunmi. [I]
- API: `PaymentApi paymentService = new eu.ccvlab.mapi.api.PaymentService(); paymentService.payment(externalTerminal, payment, paymentDelegate);` with `Payment.builder().requestId("123456789").type(Payment.Type.SALE).amount(new Money(new BigDecimal("0.05"), Currency.getInstance("EUR"))).build()`. Delegate: `onPaymentSuccess(PaymentResult)`, `onError(Error)`, `printMerchantReceiptAndSignature(PaymentReceipt)`, `printCustomerReceiptAndSignature`, `printDccOffer`, `printJournalReceipt`, `storeEJournal(String)`, `askMerchantSignature/askCustomerSignature/askCustomerIdentification(Callback)`. Other: `paymentService.abort(...)`, `abortOnNewConnection`, `TerminalService.recoverPayment(terminal, requestId, delegate)`, `repeatLastMessage`, `reconciliationWithClosure` / period closing, `cardCircuits`, refund via `Payment.Type.REFUND` (+ `referenceNumber`), `Payment.Type.VOID`, `requestTransactionInformation` (OPI-NL). Docs: https://developer.myccv.eu/documentation/android_sdk/basic_operations/make_a_payment/
- Result fields incl. card brand: `PaymentResult.getCard().cardCircuit()` (string), plus panHash/maskedPan via `getCard().getPan()`, approvalCode, acquirerId, paymentSTAN, receiptNumber, merchantId, authorisationType, timestamp, answerCode/actionCode/returnCode, cardHolderAuthentication, customer/merchant receipts via delegate. The CardCircuit enum includes MAESTRO, MASTER_CARD, VISA, VPAY, AMEX, ... but no BCMC (see 1.6) [V list, ? Bancontact label].
- Licensing/certification: the AAR is gated (401). Certification is mandatory for every integration ("Every integration that initiates payments on a terminal of CCV needs to be certified"); the ECR test list is public (attended: C1A happy flow, C1E declined/aborted, F1A/F1B/F1D abort, S1A-S1D amounts incl. 0.00, negative and EUR 999.999,99, Q1B/T1A connection loss and recovery with T2 = 50 s, M1A-M3A e-journal, L1A-L2B reprint, U1A-U1E signature/identification/split payment, R1A-R1B timeouts, H1A-H2A card removal / power loss). https://developer.myccv.eu/documentation/certification/introduction/ . No public price/licence text found. [?]
- Rust/Linux: the SDK is a Java AAR (JVM only), so usable on Android via JNI/Kotlin bridge, not on Linux. The Linux build must use Path A or Path C. [I]

---------------------------------------------------------------------------------------------------
## 4. CCV Belgium specifics

- Belgian terminal line-up on ccv.eu/be-nl: CCV Compact A77 (mobile), CCV Plus Mobile A960 (mobile with printer), CCV Duo Base A80-A35 (fixed counter). Accepted: Bancontact, Visa, Visa Debit, Mastercard, Mastercard Debit, Apple Pay, Google Pay, American Express. https://www.ccv.eu/be-nl/betaaloplossingen . Earlier search snippets also mention Mobile A920 and Payconiq by Bancontact QR on the terminal. The "CCV Fly" is a Swiss/DE product (Lightspeed CH page: VX820, VX680, Fly D200); not listed for Belgium. https://www.lightspeedhq.com/ch-de/integrationen/ccv/
- Protocols for ECR: CCV BE integrated-solutions page (Nexus Pad A35, PayDroid): "Dankzij het ZVT- of O.P.I-kassaprotocol is een snelle en eenvoudige integratie met je bestaande kassasysteem gegarandeerd" => ZVT and OPI both offered. https://www.ccv.eu/be-nl/grootzakelijke-oplossingen/betaalterminals/kassagekoppelde-oplossingen . Whether that Belgian OPI is the NL or the DE dialect and what port: [?]. SDK docs cover OPI-NL, OPI-DE, OPI-CH only.
- Cloud API in Belgium: Payment API support list says "Selected few" countries for terminal and there is a CCV helpdesk in Belgium; Odoo CCV cloud module claims to work with "all CCV terminals registered on CCV Cloud". https://apps.odoo.com/apps/modules/17.0/cr_pos_ccv_payment [vendor claim]
- Takeover question: I found NO evidence that CCV took over the "Bancontact Payconiq" terminals. What I did find: (1) CCV was "the first payment services provider to implement ... Payconiq on its payment terminal in Belgium" (April 2020, Payconiq QR on terminal); (2) Payconiq by Bancontact was renamed "Bancontact Pay" (late 2025); (3) Worldline's Belgian/Luxembourg in-store acquiring + Ingenico terminals (about 16,000 merchants) went to Axepta BNP Paribas Benelux in 2021, not to CCV; (4) Fiserv acquired CCV Group (2025-03-19). https://newsroom.bnpparibasfortis.be/axepta-bnp-paribas-announces-the-closing-of-the-acquisition-of-ingenico's-in-store-activities-in-belgium , https://www.belganewsagency.eu/payment-app-payconiq-rebranded-to-bancontact-pay , https://www.finextra.com/newsarticle/45675/fiserv-acquires-ccv-to-boost-growth-across-europe
- Merchant contract prerequisites (inferred): terminal ID/TMS id from CCV, Bancontact acquiring via CCV (or other acquirer on the CCV terminal), fiscal "boîte noire" is unrelated to CCV. Belgian fiscal rules require the card payment to be registered in the sale with the payment-method class; CCV gives no fiscal info. [I]

---------------------------------------------------------------------------------------------------
## 5. What can actually be implemented from public docs

1. Payment API `terminal` (cloud): FULLY specified and testable today (needs only a CCV test API key and a simulated terminal ip/port from CCV). Works from Rust on Android and Linux with plain HTTPS. Risks: internet dependency on both sides, API key must live on a backend (CCV glossary forbids storing it on a store device), terminal model/Belgian eligibility must be confirmed with CCV, browser wake-up needs a browser reaching the terminal (use cloud wake-up/CLOUD_CONNECT), Bancontact scheme is not exposed as a structured field (cardCircuit string + receipt text only).
2. Raw OPI-NL over LAN (Rust, both platforms, no JVM): framing, channel model, ports 4100/4102, request/response shapes, abort, recovery and printing are publicly documented well enough to write a client, but CCV's NL profile specifics (Bancontact CardCircuit value, Elme extensions) are only inferable from OPI-DE/Italian samples; needs a real Belgian terminal for traces and CCV certification. Best offline behaviour (LAN only, FDM-compatible).
3. mAPI AAR: only after CCV issues credentials (401); Android-only; lets a Sunmi D3 Pro drive a LAN terminal in principle; no Linux.

Open questions to ask CCV Belgium: (a) terminal model/firmware list for Cloud Payment API in BE; (b) OPI flavour and ports on Belgian A77/A960/A80-A35 (OPI-NL 4100/4102 vs OPI-DE 20002/20007); (c) CardCircuit string for Bancontact; (d) simulator host/ip/port; (e) licence/certification fee for LAN OPI without mAPI; (f) whether ZVT is allowed as alternative.

## Source index (all fetched 2026-10-12)
developer.myccv.eu: /documentation/payment_api/ , /general/{authentication,environments,communication,idempotency,webhooks,notifications,error_handling,transaction_types}/ , /online_payments/payment_methods/terminal/ , /basic_operations/{payment_status,refund,cancel_payment}/ , /developer_resources/payment_testing/ , /documentation/glossary/ , /documentation/android_sdk/** , /documentation/certification/** , /reference/mapi/** (javadoc) , https://api.psp.ccv.eu/api/v1/openapi
Third party: github.com/AlexandrMaystruk/OPI_Terminal , gist t-oster a1bed2bb82d566bbdb90706d521a8f83 , github.com/realbite/blix-opi , Aevi/Diebold OPI PDF (sebeto.com) , docs.oracle.com/cd/E67482_01/oscar (CCVpos/CCV ITS) , help.unzer.com CCV POS integration , ccv.eu/be-nl pages , lightspeedhq.com CCV CH page , apps.odoo.com cr_pos_ccv_payment
