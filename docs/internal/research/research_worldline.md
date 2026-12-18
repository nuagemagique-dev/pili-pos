# Worldline ECR integration paths for a Belgian POS (research, 2026-10-12)

Scope: every public way a cash register (ECR) can send an amount to a Worldline terminal in Belgium and read the result back. Web research only, no code changed.

Legend used throughout:
- **[VERIFIED]** = read on the cited public page / file today.
- **[INFERRED]** = deduced from verified material, not stated by Worldline.
- **[NOT PUBLIC]** = needs partner login / NDA / contact with Worldline.

Local copies of everything fetched (raw HTML, OpenAPI YAML, text dumps) are in the same scratchpad directory under `wl/`, `sp/`, `odoo/`, `ctepzip/`.

## 0. Summary table

| Path | Terminals | Link ECR to terminal | Spec public? | Belgium / Bancontact |
|---|---|---|---|---|
| A. Terminal API (nexo Retailer 5.1 JSON, REST, cloud-to-cloud) | Android SmartPOS terminals running the "Terminal API" app from the SmartPOS Store | HTTPS from your server/POS to Worldline cloud; terminal holds a WebSocket to the cloud. Terminal MUST be cloud-connected | YES, full OpenAPI (see section 1) | Not stated in the Terminal API docs. Sample receipts show Brussels merchant, Maestro AID, Belgian acquirer id. Bancontact is not an enum value (CardBrand is free text) [INFERRED works] |
| B. C-TEP over TCP/IP (legacy "Banksys" ECR protocol) | Yomani XR/ML, Yomani touch, Yoximo (EOL: repairs end 2027-12-31) | Terminal dials OUT to a TCP server run by the ECR (port configurable, 9000 / 9001 / 9050 seen) | NO. Only the proprietary "Easy Integrator" (libeasyctep) library is distributed to certified partners. A copy is publicly downloadable from Odoo's CDN | YES, this is the incumbent Belgian path (Bancontact native) |
| C. WPI (Worldline Payment Interface), Android intents, app-to-app on the SAME device | Ingenico VALINA, Castles Saturn 1F2, Ingenico AXIUM EX8000 / DX8000 (SmartPOS); plus Tap on Mobile on any Android phone/tablet (Sunmi V3 explicitly mentioned) | Your POS app and the Worldline payment app on the same Android device; `startActivityForResult` | YES, versions 2.0 to 2.3 and the Tap on Mobile profile are readable without login | Tap on Mobile lists Belgium; `WPI_BRAND_NAME_BANCONTACT` is in the brand enum |

Key takeaway for a Rust engine that must run on Android AND Linux:
- Path A is the only one implementable end to end from public docs on both OSes (plain HTTPS+JSON), but you need a Worldline-issued API key, an `IntegratorId`, and a supported Android terminal registered with a UMID/UTID.
- Path C works only where your POS runs on the same Android device as the payment app (Android only; on Linux impossible).
- Path B (C-TEP) needs Worldline's binary library or a protocol spec that is not public; the binary is only 32-bit ARM Linux (RPi) and Windows x86 as distributed by Odoo.

---

## 1. Worldline Terminal API (nexo Retailer 5.1, JSON)

### 1.1 Sources (all public, no login)
- Site root and nav: https://docs.terminal.worldline-solutions.com/
- https://docs.terminal.worldline-solutions.com/build-your-integration/sending-your-first-request
- https://docs.terminal.worldline-solutions.com/build-your-integration/overview-of-async-processing
- https://docs.terminal.worldline-solutions.com/build-your-integration/understanding-our-protocol
- https://docs.terminal.worldline-solutions.com/build-your-integration/how-to-setup-your-terminal
- https://docs.terminal.worldline-solutions.com/build-your-integration/migration-plan-to-v5-1-wl1-0-0
- https://docs.terminal.worldline-solutions.com/explore-our-solutions/cloud-integration
- https://docs.terminal.worldline-solutions.com/explore-our-solutions/nexo-retailer-v5
- https://docs.terminal.worldline-solutions.com/release-notes
- https://docs.terminal.worldline-solutions.com/FAQ
- /api-reference is a Redoc page (client-side rendered). The page source contains the spec location:
  `window.apiUrl = 'https://wjx44tdpp7.execute-api.eu-west-3.amazonaws.com/OpenAPI/terminal-api-openapi-spec/openapi-v2.yaml'`
  The v1 spec is at `.../openapi.yaml` in the same folder. I downloaded both (v2: `openapi: 3.1.1`, `version: 5.1-WL2.1.1`, 314 KB). Everything below tagged "spec" is from `openapi-v2.yaml`.

### 1.2 Environments and base URLs [VERIFIED, spec `servers:`]
```
servers:
  - url: https://api.terminal.iacc.global.worldline-solutions.com
    description: Integration

  - url: https://api.terminal.global.worldline-solutions.com
    description: Production
```
The "Sending your first request" page: "the API base URL for the integration environment is: https://api.terminal.iacc.global.worldline-solutions.com".

### 1.3 Versions [VERIFIED, release notes]
- v1 (`/api/v1/...`, ProtocolVersion `5.1-WL1.0.0`) still works "unchanged".
- v2 (`/api/v2/...`, released 2026-07-01 as 2.0.0; current 2.1.0 on 2026-08-05; spec version `5.1-WL2.1.1`). Use v2 for new work.
- v2 breaking changes (verbatim from release notes): "on /api/v2, read the payload from body.data instead of the root of the response"; errors "read errors from body.message"; "Header.SalesSystemInfo is required and must include an IntegratorId (max 140 characters) and at least one SaleSoftware entry, each with a Type and a Status.VersionNumber"; "Header.ExchangeIdentification is now validated as a UUID"; "Send ProtocolVersion: "5.1-WL2.x.x" in the request header."
- Spec header: `ExchangeIdentification` "Must be a UUID (v4 or v7). This value serves as the idempotency key - if the same ExchangeIdentification is sent again, the system will return the cached response instead of processing a new transaction." Release notes 1.5.0: "Cached entries are retained for 7 days." and "In-flight duplicates wait for the original response; already-completed duplicates return the cached response immediately."

### 1.4 Authentication [VERIFIED]
- Spec: `securitySchemes: JWT: type: http, scheme: bearer, bearerFormat: JWT`, every operation has `security: - JWT: [ ]`.
- Cloud integration page: "API Key Authentication (Bearer token): Each integration uses a unique API key. This key must be sent in every request as a Bearer token, for example: Authorization: Bearer <YOUR_API_KEY>".
- FAQ: "How do I obtain an API key? API keys can be requested via email by contacting the support team." Contact: **terminalapi@worldline.com** ("If not, please contact terminalapi@worldline.com"). There is no documented OAuth/token endpoint; the key is issued out of band by email (so: static bearer, treat as secret, "Ensure that you securely store or delete the email containing the API key").
- Sync "first request" page headers table: `Content-Type: application/json`, `Authorization: Bearer {YOUR_TOKEN}`.
- Transport: "HTTPS with HSTS".

### 1.5 Terminal prerequisites, countries, models, cloud connectivity
- **Must be cloud-connected** [VERIFIED]: "Ensure your terminal is powered on and connected to the internet via Ethernet or Wi-Fi."; "Terminal Registration: Your terminal must be registered with Worldline and assigned a unique terminal ID."; "Send a request to the terminal over WebSocket to initiate the payment."; HTTP 404 = "Not Found (In case of an unknown MERCHANT_ID or TERMINAL_ID, as well if the terminal is not connected)." Cloud page: "Direct API integration from your server to Worldline payment terminals - no local server or device middleware required." There is NO documented local-LAN mode.
- Terminal setup [VERIFIED, how-to-setup-your-terminal]: download the "Terminal API" app from the "SmartPOS Store" app on the terminal; open it; "Enter the data provided to you (UMID and UTID). Double-check this information, as any errors will prevent server communication."; choose "PRODUCTION" or "INTEGRATION"; toggle it on until the cloud icon turns green. Terminal must be initialised ("Setup menu -> Configuration -> Initialisation"). Path parameters: `{umid}` = merchant id (UMID), `{utid}` = terminal id (UTID).
- Terminal families named in the Terminal API docs [VERIFIED]: "S1U2" (setup page, blog), "Castle and Integrated terminals" (release notes 1.2.3), an example `TerminalModel: "YOMANI XR"` in an admin PaymentInformation response (with Swiss data: CountryCode 756, CHF, `AcquirerProtocol: "ep2"`; that is an example payload, not proof of Yomani support). The Terminal API app runs on Android SmartPOS terminals; WPI overview page lists the SmartPOS devices: "Ingenico VALINA, Castles Saturn 1F2, Ingenico AXIUM EX8000, Ingenico AXIUM DX8000" (https://docs.smartpos.worldline-solutions.com/SmartPOS/Partner-Center/WPI/index).
- **Belgium?** The Terminal API docs contain NO country list [VERIFIED absence]. Evidence it is used in Belgium [INFERRED]: sample receipts print "QA NIEXP / Chau. de Haecht 1442 / 1130 Brussels" (Worldline Belgium HQ address) and "Haechtsesteenweg 1441 / 1130 Brussel", Belgian-style acquirer id "Acq-Id: 999100022", `CardBrand: MAESTRO` with `ApplicationIdentifier: A0000000043060`, and customer language FR. Worldline's own marketing for Belgian ECR integration (https://worldline.com/nl-be/home/main-navigation/knowledge/knowledge-hub/blogs/2023/ecr-integration.html) does not name Terminal API. Worldline Terminal API product page (https://worldline.com/en/home/main-navigation/solutions/merchants/terminal-api-cloud) has a contact form only and no availability list. => Ask terminalapi@worldline.com explicitly: "Is Terminal API Cloud live for Belgian acquiring (Worldline BE) on Valina/Axium/Saturn, with Bancontact?"
- **Yomani/Yoximo (C-TEP) are not Android terminals**; the Terminal API app is installed via the SmartPOS Store so Yomani/Yoximo are not Terminal API targets [INFERRED].
- **Bancontact**: no enum, `Environment.Card.CardBrand` is a free `string` (min 1, max 35). In WPI the brand enum includes `WPI_BRAND_NAME_BANCONTACT`; the nexo layer maps the "application label from the payment app" ("The payment brand in Card Acquisition responses now correctly uses the application label from the payment app instead of a hardcoded value", release 1.5.0). So expect `CardBrand` to carry the application label / brand text (e.g. "Bancontact" or "MAESTRO"); do not hard-code an enum, match case-insensitively and keep the raw string [INFERRED].

### 1.6 Endpoints (spec v2, all `POST`, all with `Authorization: Bearer`)
Verbatim from the spec `paths:` (prefix = base URL):
```
/api/v2/merchants/{umid}/terminals/{utid}/payments            post_async_payment_service  (payments/reversals/pre-auth) -> 202 + webhook
/api/v2/merchants/{umid}/terminals/{utid}/payments/sync       post_sync_payment           "The connection is kept open until the terminal returns a response or the 4-minute timeout is reached."
/api/v2/merchants/{umid}/terminals/{utid}/device              post_async_device           (UI/Device control)
/api/v2/merchants/{umid}/terminals/{utid}/device/sync         post_sync_device
/api/v2/merchants/{umid}/terminals/{utid}/status              post_async_status           (MessageStatus)
/api/v2/merchants/{umid}/terminals/{utid}/status/sync         post_sync_status
/api/v2/merchants/{umid}/terminals/{utid}/reconciliation      post_async_reconciliation
/api/v2/merchants/{umid}/terminals/{utid}/reconciliation/sync post_sync_reconciliation
/api/v2/merchants/{umid}/terminals/{utid}/admin               post_async_admin
/api/v2/merchants/{umid}/terminals/{utid}/admin/sync          post_sync_admin
/api/v2/merchants/{umid}/terminals/{utid}/payments/abort      post_abort                  "Signals the terminal to abort the **ongoing** transaction. If no transaction is in progress, the request is ignored."
```
v1 additionally had `GET /api/v1/merchants/{umid}` ("The endpoint can be used by integrators to verify with a terminal is connected before sending requests.") and the deprecated `/tapi`. v2 description: "`GET /merchants/{umid}` additionally returns `umid` and `connectedTerminals`." (the path is not listed in the v2 YAML `paths:`; example response `{"data":{"umid":"SCS-280505","connectedTerminals":["26197214","26197215"]},"requestId":"..."}`).

Responses and envelope (spec description, verbatim):
```
Success (2xx) - synchronous requests that return a payload wrap the Nexo message in data:
{ "data": { }, "requestId": "550e8400-e29b-41d4-a716-446655440000" }
Requests accepted without a payload are acknowledged with only a requestId (202 Accepted for async requests and for sync requests that timed out before the terminal responded).
Error (4xx / 5xx):
{ "message": "ExchangeIdentification must be a valid UUID", "requestId": "550e8400-e29b-41d4-a716-446655440000" }
```
HTTP codes (cloud-integration page): 200, 400 invalid JSON, 401 bad/missing key, 404 unknown merchant/terminal or terminal not connected, 408, 429 ("Apply exponential backoff"), 500, 503. Sync call that exceeds 4 minutes returns **202** with only `requestId` (the final result is then NOT delivered; recover with the status endpoint). Async needs `Header.WebhookUrl` (HTTPS, publicly reachable, valid cert chain, must answer 20x) and `Header.NumberOfRetries`.

Spec text for the two Worldline header extensions: "`NumberOfRetries`: ... number of times to retry delivering the response to the `WebhookUrl` server if it is unavailable or returns an error. **Mandatory for asynchronous requests; ignored for synchronous requests.**" (schema: integer, minimum 1, maximum 1 in v2 spec; the async-processing page says min 0 max 3, and the examples use 3: inconsistent, use 1 to be safe) and "`WebhookUrl`: Destination endpoint for the webhook callback ... Mandatory for asynchronous requests; ignored for synchronous requests."

### 1.7 Header and SalesSystemInfo / IntegratorId [VERIFIED, spec]
```
Header:  required: ProtocolVersion, ExchangeIdentification, CreationDateTime, InitiatingParty, SalesSystemInfo
  ProtocolVersion: const "5.1-WL2.1.1"
  CreationDateTime: date-time (example "2020-05-04T18:13:51.0+01:00")
  ExchangeIdentification: UUID v4 or v7, max 36, idempotency key
  InitiatingParty: { Identification (1..35 chars, required), Type: enum [Merchant] }
SalesSystemInfo: required IntegratorId (string, maxLength 140, "Identifier of the integrator."), SaleSoftware (array minItems 1)
SaleSoftware: required Type (non-blank), Status.VersionNumber (non-blank); optional SubTypeInformation, Identification{ProviderIdentification, Identification, SerialNumber}
```
Release notes: "Add a Header.SalesSystemInfo block (IntegratorId + at least one SaleSoftware with Type and Status.VersionNumber). **Request the new values from your contact within Worldline**". So the IntegratorId is issued by Worldline (example value `"9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"`); missing/incomplete blocks => 400.

Onboarding/certification: the docs do not describe a certification gate for Terminal API. What is gated: API key (by email), IntegratorId (from your Worldline contact), UMID/UTID (provided by Worldline), and an integration-environment terminal ("development terminal" per FAQ). Whether a Belgian fiscal-POS go-live needs a Worldline sign-off is [NOT PUBLIC]. The Belgian ECR certification mailbox is below in section 2.

### 1.8 Amount format
`TransactionDetails.TotalAmount`: `type: number, format: double` in MAJOR units (example `104.11`, `100`, `10.11`, tip `Gratuity: 3.00`), `Currency`: ISO 4217, 3 chars. FAQ warning: "When working in test systems, when sending a round number as a total amount, it may trigger special errors. When working in test systems is better to use numbers with decimals." => Serialize with exactly 2 decimals from integer cents in your Rust engine (do not use f32; build the JSON number from cents / 100 carefully, e.g. write the literal string).

### 1.9 Request: payment (verbatim spec example, YAML as in the spec; JSON equivalent is 1:1)
Sync "first request" page, verbatim curl:
```
curl --location 'https://api.terminal.iacc.global.worldline-solutions.com/api/v1/merchants/YOUR_MERCHANT_ID/terminals/YOUR_TERMINAL_ID/payments/sync' \\
--header 'Content-Type: application/json' \\
--header 'Authorization: Bearer YOUR_TOKEN' \\
--data '{
  "SaleToPOIServiceRequest": {
    "Header": {
      "MessageFunction": "SaleFinancialServiceRequest",
      "ProtocolVersion": "5.1-WL1.0.0",
      "ExchangeIdentification": "642",
      "CreationDateTime": "2024-11-15T10:30:00.0+01:00",
      "InitiatingParty": {
        "Identification": "YOUR_MERCHANT_ID",
        "Type": "Merchant"
      }
    },
    "ServiceRequest": {
      "ServiceContent": "FinancialPaymentRequest",
      "PaymentRequest": {
        "PaymentTransaction": {
          "TransactionType": "CardPayment",
          "TransactionIdentification": {
            "TransactionDateTime": "2024-11-15T10:30:00.0+01:00",
            "TransactionReference": "R26197055"
          },
          "TransactionDetails": {
            "Currency": "EUR",
            "TotalAmount": 100
          }
        }
      }
    }
  }'
```
(That page is the v1 form; v2 requires UUID ExchangeIdentification and SalesSystemInfo, see the v2 examples below.) Note release 2.1.0: "Payment requests with a null, empty, or literal "Null" NEXO TransactionReference are now rejected, and valid references are trimmed". FAQ: TransactionReference: "We recommend a usable value, the invoice is a valid choice." ExchangeIdentification: "a field that you can use to identify the request, it's useful for supporting you in case of problems, think of it as a tracing id" (v2: must be a UUID).

v2 spec example `SimplePaymentRequest` (verbatim YAML):
```yaml
SimplePaymentRequest:
  summary: Simple Payment
  value:
    SaleToPOIServiceRequest:
      Header:
        MessageFunction: SaleFinancialServiceRequest
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: SaleTermA
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
        NumberOfRetries: 3
      ServiceRequest:
        Environment:
          POI:
            Identification:
              Identification: POITerm1
        ServiceContent: FinancialPaymentRequest
        PaymentRequest:
          PaymentTransaction:
            TransactionType: CardPayment
            TransactionIdentification:
              TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
              TransactionReference: R26197055
            TransactionDetails:
              Currency: EUR
              TotalAmount: 104.11
            AccessibilitySettings:
              VoiceGuidance: 0
              DisplayFontSize: 0

```

Notes on this request (verified from spec): `Environment.POI.Identification.Identification` = the POI/terminal id; `ServiceContent: FinancialPaymentRequest`; `TransactionType` enum is `CardPayment | Refund | Reservation`; `Header.WebhookUrl`/`NumberOfRetries` present = async (use `/payments`), absent = sync (`/payments/sync`). `Context.PaymentContext.CardDataEntryMode` / `Context.SaleContext.AllowedEntryMode` (`Tag, Physical, MagneticStripe, BarCode, ICC, QRCode, OpticalCode, Unknown, AccountData, ProximityReader, CardOnFile`) can restrict entry modes. `Environment.POI.Capabilities.MessageCapabilities[].Destination` (MerchantReceipt / CardholderReceipt), `AvailableFormat` (SimpleText | JSON) control receipts. `Context.SaleContext.SaleTerminalData.SaleCapabilities: [PrinterReceipt]` => the terminal skips printing (receipt delegation off, "Control whether the terminal prints the receipt", release 1.4.6); receipt data is still returned.

### 1.10 Response: payment (success)
Spec example `SimplePaymentResponse` (sync, envelope with `data`), verbatim:
```yaml
SimplePaymentResponse:
  summary: Simple Payment
  description: |
    Synchronous payment response, with the Nexo payload wrapped inside the envelope's `data` field.
  value:
    data:
      SaleToPOIServiceResponse:
        Header:
          MessageFunction: SaleFinancialServiceResponse
          ProtocolVersion: "5.1-WL2.1.1"
          ExchangeIdentification: "550e8400-e29b-41d4-a716-446655440000"
          CreationDateTime: "2026-05-07T14:35:22.0+01:00"
          InitiatingParty:
            Identification: WL000D5T0000004
            Type: Merchant
          SalesSystemInfo:
            IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
            SaleSoftware:
              - Type: "ECR"
                SubTypeInformation: "Checkout"
                Identification:
                  ProviderIdentification: "YourSoftware"
                  Identification: "YourPOS"
                  SerialNumber: "SN-0001"
                Status:
                  VersionNumber: "1.4.2"
        ServiceResponse:
          Response:
            Result: Success
          PaymentResponse:
            PaymentTransaction:
              TransactionType: CardPayment
              TransactionIdentification:
                TransactionDateTime: "2026-05-07T14:35:22.0+01:00"
                TransactionReference: R26197055
              TransactionDetails:
                Currency: EUR
                TotalAmount: 104.11
              TransactionResponse:
                AuthorisationResult:
                  ResponseToAuthorisation:
                    Response: Approved
                  AuthorisationCode: "678803"
    requestId: "550e8400-e29b-41d4-a716-446655440000"

```

Richer success example `PaymentRequestWithTipResponse` (verbatim) showing card brand, entry mode, authentication, POI transaction id and the receipts:
```yaml
PaymentRequestWithTipResponse:
  summary: Payment Request with Tip
  value:
    SaleToPOIServiceResponse:
      Header:
        MessageFunction: SaleFinancialServiceResponse
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: WL000D5T0000004
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
        NumberOfRetries: 3
      ServiceResponse:
        Environment:
          Acquirer:
            Identification:
              Identification: "00999100022"
          Merchant:
            Identification:
              Identification: WL000D5T0000004
          POI:
            Identification:
              Identification: "26197214"
          Card:
            CardBrand: VISA CREDIT
            MaskedPin: XXXXXXXXXXXX0119
          CardHolder:
            Language: FR
            Authentication:
              - AuthenticationMethod: OfflinePIN
              - AuthenticationMethod: SignatureCapture
        Context:
          PaymentContext:
            OnLineContext: false
            CardDataEntryMode: Physical
          SaleContext:
            SaleIdentification: SaleTermA
        ServiceContent: FinancialPaymentResponse
        PaymentResponse:
          SaleTransactionIdentification:
            TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
            TransactionReference: R26197055
          POITransactionIdentification:
            TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
            TransactionReference: "2;00999100022;19940829991;79429;010099910002219940829991;"
          RetailerPaymentResult:
            TransactionType: CardPayment
            RequestedTransaction:
              TransactionType: CardPayment
              AdditionalService:
                - Gratuity
              TransactionIdentification:
                TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
                TransactionReference: "579"
              TransactionDetails:
                TotalAmount: 104.11
                Currency: EUR
                DetailedAmount:
                  Gratuity: 3.00
            TransactionResponse:
              AuthorisationResult:
                ResponseToAuthorisation:
                  Response: Approved
                AuthorisationCode: "00"
            CustomerLanguage: FR
          PaymentReceipt:
            - DocumentQualifier: CustomerReceipt
              OutputContent:
                MessageDestination: CardholderReceipt
                Format: SimpleText
                MessageContent: |
                  --------------------------------
                                  QA NIEXP
                            Chau. de Haecht 1442
                                1130 Brussels
                                --------------------------------
                  
                            ***Cardholder Receipt***
                            
                        Purchase
                        VISA CREDIT contactless
                        XXXXXXXXXXXX0119
                        Account Type:             Credit
                        
                        03.07.2024              14:16:23
                        Trm-Id:                 26197214
                        AID:              A0000000031010
                        Trx. Seq-Cnt:              79429
                        Trx. Ref-No:         19940829991
                        Auth. Code:               057737
                        Acq-Id:                999100022
                        
                        
                        Total-EFT EUR:             104.11
                        
                        Transaction OK
            - DocumentQualifier: CashierReceipt
              OutputContent:
                MessageDestination: MerchantReceipt
                Format: SimpleText
                MessageContent: |
                  --------------------------------
                                  QA NIEXP
                            Chau. de Haecht 1442
                                1130 Brussels
                                --------------------------------
                  
                        Purchase
                        VISA CREDIT contactless
                        XXXXXXXXXXXX0119
                        Account Type:             Credit
                        
                        03.07.2024              14:16:23
                        Trm-Id:                 26197214
                        Act-Id:                       40
                        AID:              A0000000031010
                        Trx. Seq-Cnt:              79429
                        Trx. Ref-No:         19940829991
                        Auth. Code:               057737
                        Acq-Id:                999100022
                        E4B00E9F1B979BCEF016662BF9C201D5
                                                            02/10
                                                            
                        
                        Total-EFT EUR:             104.11
                        
                        Transaction OK
        Response:
          Response: Success

```

**Spec inconsistencies you must tolerate (verified):**
1. The `Response` schema declares `Response: enum [Failed, Successful]` + `ResponseReason` (required) + `AdditionalResponseInformation`, but the success examples show three different shapes: `Response: {Result: Success}` (SimplePaymentResponse), `Response: {Response: Success}` (PaymentRequestWithTipResponse, ReversalResponse) and `Response: {Response: Successful}` (CardAcquisition / status examples). The docs page says "The Response field will contain one of three values: Success / Failure / Warning". => Parse the status leniently: treat `Response.Result` OR `Response.Response` in {Success, Successful} as success, `Failed|Failure` as failure, `Warning` as "check details". The authoritative approval signal is `PaymentResponse.RetailerPaymentResult.TransactionResponse.AuthorisationResult.ResponseToAuthorisation.Response == "Approved"` (enum: Approved, Declined, PartialApproved, Suspended, TechnicalError). Spec note: "Approved: ... This value is also returned for signature transactions; check `Environment.Cardholder.Authentication[].AuthenticationMethod` for `PaperSignature`" and "Do not infer signature obligation from ...ResponseToAuthorisation.Response."
2. The response examples show `Card: {CardBrand, MaskedPin}` and `CardHolder` while the schema names are `MaskedPAN` and `Cardholder`. Accept both spellings.
3. Amount echoed back: `RetailerPaymentResult.RequestedTransaction.TransactionDetails.TotalAmount` (+ `Currency`, `DetailedAmount.Gratuity`). There is no separate "authorised amount" field in the nexo response; the sale amount you sent is echoed. For partial approval look at `ResponseToAuthorisation.Response == PartialApproved` (amount not documented) [NOT PUBLIC].

Fields giving what you asked for (all [VERIFIED] from the examples/schema above):
| Need | Field |
|---|---|
| Overall result | `ServiceResponse.Response.Result` / `.Response` (see inconsistency above) |
| Failure code | `ServiceResponse.Response.ResponseReason` (Aborted, Busy, Cancel, DeviceOut, WrongPIN, UnreachableHost, UnavailableService, UnavailableDevice, Refusal, PaymentRestriction, NotFound, NotAllowed, LoggedOut, InvalidCard, InsertedCard, InProgress) |
| Failure detail | `ServiceResponse.Response.AdditionalResponseInformation` e.g. `"WPI_ERR_COND_ABORTED:Payment aborted!"`, `"WPI_ERR_COND_USER_TIMEOUT:EFT_E_CARDHOLDER_TIMEOUT"`, `"WPI_ERR_COND_MISSING_MANDATORY_PARAMETER:EFT_E_PARAMETER_AMOUNT_MISSING"` (these are the WPI error conditions, so Terminal API sits on top of WPI) |
| Approval | `...TransactionResponse.AuthorisationResult.ResponseToAuthorisation.Response` + `AuthorisationCode` (min 6 max 8 chars; sample "678803", "00") |
| Amount / currency | `...RetailerPaymentResult.RequestedTransaction.TransactionDetails.TotalAmount`, `Currency`, tip in `DetailedAmount.Gratuity` |
| Card brand | `ServiceResponse.Environment.Card.CardBrand` (free string, e.g. "VISA CREDIT", "MAESTRO"); AID in `Environment.Card.ApplicationIdentifier` (e.g. `A0000000043060`); masked PAN `Environment.Card.MaskedPAN` (example key `MaskedPin`); card expiry YYMM in `Environment.Card.PlainCardData.ExpiryDate` (since 2.0.0). For Card Acquisition: `CardAcquisitionResponse.PaymentBrand`. There is NO field literally called `PaymentInstrumentData`. |
| Entry mode | `ServiceResponse.Context.PaymentContext.CardDataEntryMode` (enum Tag, Physical, MagneticStripe, ICC, QRCode, OpticalCode, Unknown; note: no explicit "contactless" value, example "Physical" for a contactless Visa; contactless is not distinguishable here) |
| CVM | `Environment.Cardholder.Authentication[].AuthenticationMethod` (OfflinePIN, OnLinePIN, SignatureCapture, PaperSignature, ...) |
| POI txn id | `PaymentResponse.POITransactionIdentification.{TransactionDateTime, TransactionReference}`; sample value `"2;00999100022;19940829991;79429;010099910002219940829991;"` (this is the WPI `paymentSolutionReference`; REQUIRED later for reversal / referenced refund) |
| Sale txn id | `PaymentResponse.SaleTransactionIdentification.{TransactionDateTime, TransactionReference}` (echo of the `TransactionReference` you sent, release 1.4.6) |
| Receipts | `PaymentResponse.PaymentReceipt[]` = `{DocumentQualifier: CustomerReceipt|CashierReceipt, RequiredSignatureFlag?, OutputContent:{MessageDestination: CardholderReceipt|MerchantReceipt, Format: SimpleText, MessageContent (max 20000 chars)}}` ; JSON-structured receipts available if `AvailableFormat` contains `JSON` |
| Terminal/merchant/acquirer ids | `Environment.POI.Identification.Identification` (TID), `Environment.Merchant...`, `Environment.Acquirer...` |

Failure example (spec `SimplePaymentErrorResponse`), verbatim:
```yaml
SimplePaymentErrorResponse:
  summary: Simple Payment with Error
  value:
    SaleToPOIServiceResponse:
      Header:
        MessageFunction: SaleFinancialServiceResponse
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: WL000D5T0000004
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
        NumberOfRetries: 3
      ServiceResponse:
        Environment:
          Merchant:
            Identification:
              Identification: WL000D5T0000004
          POI:
            Identification:
              Identification: 26197214
        Context:
          SaleContext:
            SaleIdentification: SaleTermA
        ServiceContent: FinancialPaymentResponse
        Response:
          Response: Failed
          ResponseReason: NotAllowed
          AdditionalResponseInformation: WPI_ERR_COND_MISSING_MANDATORY_PARAMETER:EFT_E_PARAMETER_AMOUNT_MISSING

```

ResponseReason examples (verbatim), user abort and refusal:
```yaml
ResponseReasonAbortedResponse:
  summary: "ResponseReason example: Aborted"
  value:
    SaleToPOIServiceResponse:
      Header:
        MessageFunction: SaleFinancialServiceResponse
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: WL000D5T0000004
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              Status:
                VersionNumber: "1.4.2"
      ServiceResponse:
        Environment:
          Merchant:
            Identification:
              Identification: WL000D5T0000004
          POI:
            Identification:
              Identification: 26197214
        Context:
          SaleContext:
            SaleIdentification: SaleTermA
        ServiceContent: FinancialPaymentResponse
        Response:
          Response: Failed
          ResponseReason: Aborted
          AdditionalResponseInformation: "WPI_ERR_COND_ABORTED:Payment aborted!"

```

```yaml
ResponseReasonRefusalResponse:
  summary: "ResponseReason example: Refusal"
  value:
    SaleToPOIServiceResponse:
      Header:
        MessageFunction: SaleFinancialServiceResponse
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: WL000D5T0000004
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              Status:
                VersionNumber: "1.4.2"
      ServiceResponse:
        Environment:
          Merchant:
            Identification:
              Identification: WL000D5T0000004
          POI:
            Identification:
              Identification: 26197214
        Context:
          SaleContext:
            SaleIdentification: SaleTermA
        ServiceContent: FinancialPaymentResponse
        Response:
          Response: Failed
          ResponseReason: Refusal
          AdditionalResponseInformation: "WPI_ERR_COND_USER_TIMEOUT:EFT_E_CARDHOLDER_TIMEOUT"

```

Message rejection (e.g. malformed/duplicate; HTTP is still 200/webhook with this body), verbatim:
```yaml
MessageRejectionResponse:
  summary: Message Rejection
  value:
    data:
      SaleToPOIMessageRejection:
        Header:
          MessageFunction: Rejection
          ProtocolVersion: "5.1-WL2.1.1"
          ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
          CreationDateTime: "2020-05-04T18:13:51.0+01:00"
          InitiatingParty:
            Identification: WL000D5T0000004
            Type: Merchant
          SalesSystemInfo:
            IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
            SaleSoftware:
              - Type: "ECR"
                SubTypeInformation: "Checkout"
                Identification:
                  ProviderIdentification: "YourSoftware"
                  Identification: "YourPOS"
                  SerialNumber: "SN-0001"
                Status:
                  VersionNumber: "1.4.2"
          WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
          NumberOfRetries: 3
        Reject:
            RejectReason: UnableToProcess

    requestId: "550e8400-e29b-41d4-a716-446655440000"
```

`Reject.RejectReason` enum: UnableToProcess, InvalidMessage, ParsingError, Security, InitiatingParty, RecipientParty, DuplicateMessage, ProtocolVersion, MessageType.

### 1.11 Refund [VERIFIED]
Referenced refund (verbatim spec example). FAQ: "Referenced refund: Linked to a specific original transaction; Uses the original transaction's identification in OriginalTransaction to process the refund. Unreferenced refund: Not tied to any original transaction; OriginalTransaction is not used at all." The `OriginalTransaction.TransactionIdentification.TransactionReference` is the `POITransactionIdentification.TransactionReference` of the original payment response.
```yaml
RefundReferencedRequest:
  summary: Referenced Refund
  value:
    SaleToPOIServiceRequest:
      Header:
        MessageFunction: SaleFinancialServiceRequest
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: SaleTermA
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
        NumberOfRetries: 3
      ServiceRequest:
        Environment:
          POI:
            Identification:
              Identification: POITerm1
        ServiceContent: FinancialPaymentRequest
        PaymentRequest:
          PaymentTransaction:
            TransactionType: Refund
            TransactionIdentification:
              TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
              TransactionReference: R26197055
            OriginalTransaction:
              TransactionIdentification:
                TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
                TransactionReference: "2;00999100022;19940829991;79429;010099910002219940829991;"
            TransactionDetails:
              Currency: EUR
              TotalAmount: 104.11

```

Unreferenced refund and DCC refund examples are at spec lines 4277-4317 and 6527-6570 of `wl/openapi-v2.yaml`. Response shape = same `PaymentResponse` as a payment with `TransactionType: Refund` [INFERRED; no refund response example exists in the spec]. FAQ: refunds/reversals on a terminal in standalone mode ask for the merchant password: "The password is mandatory when the terminal is set up in standalone mode. It is a limitation of the working mode of the terminal itself that cannot be bypassed by Terminal API. If you want to avoid password, it is better to set the terminal up in ECR Integrated mode, but then you need to print the receipts yourself." (WPI 2.3 also: "Password-protected transaction types such as refund, credit, and follow-on credit must be password protected.")

### 1.12 Reversal (cancel last payment) [VERIFIED]
FAQ: "Is there any specific request for only reverting the last transaction? Is it the "Sale Service - Reversal"? Yes, please use the Reversal request for this." Spec: "A Reversal is a **technical** process to cancel a transaction *before* it has been settled (finalized)". Request goes to `/payments` or `/payments/sync` with `ServiceContent: FinancialReversalRequest`. `ReversalReason` enum: CustomerCancellation, Malfuntion (sic), MerchantCancellation, UnableToComplete. Verbatim example:
```yaml
ReversalRequest:
  summary: Reversal of Simple Payment
  value:
    SaleToPOIServiceRequest:
      Header:
        MessageFunction: SaleFinancialServiceRequest
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "541023e2-c5bb-5e62-b673-d6af31202c0f"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: SaleTermA
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
        NumberOfRetries: 3
      ServiceRequest:
        Environment:
          POI:
            Identification:
              Identification: POITerm1
        ServiceContent: FinancialReversalRequest
        ReversalRequest:
          ReversalTransaction:
            TransactionType: CardPayment
            OriginalTransaction:
              TransactionIdentification:
                TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
                TransactionReference: "2;00999100022;19940829991;79429;010099910002219940829991;"
          ReversalReason: MerchantCancellation

```

Response (verbatim; note the payload key is `FinancialReversalResponse` in the example but `ReversalResponse` in the schema):
```yaml
ReversalResponse:
  summary: Reversal of Simple Payment
  value:
    SaleToPOIServiceResponse:
      Header:
        MessageFunction: SaleFinancialServiceResponse
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "93583c0b-81e6-5936-a13d-24cb0b599a8b"
        CreationDateTime: "2020-05-04T18:13:51.0+01:00"
        InitiatingParty:
          Identification: WL000D5T0000004
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d
        NumberOfRetries: 3
      ServiceResponse:
        Environment:
          Acquirer:
            Identification:
              Identification: "00999100022"
          Merchant:
            Identification:
              Identification: WL000D5T0000004
          POI:
            Identification:
              Identification: "26197214"
          Card:
            CardBrand: VISA CREDIT
            MaskedPin: XXXXXXXXXXXX0119
          CardHolder:
            Language: FR
            Authentication:
              - AuthenticationMethod: OfflinePIN
              - AuthenticationMethod: SignatureCapture
        Context:
          PaymentContext:
            OnLineContext: false
            CardDataEntryMode: Physical
          SaleContext:
            SaleIdentification: SaleTermA
        ServiceContent: FinancialReversalResponse
        FinancialReversalResponse:
          SaleTransactionIdentification:
            TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
            TransactionReference: R26197055
          POITransactionIdentification:
            TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
            TransactionReference: "2;00999100022;19940829991;79429;010099910002219940829991;"
          OriginalPaymentTransaction:
            TransactionType: CardPayment
            TransactionIdentification:
              TransactionDateTime: "2020-05-04T18:13:51.0+01:00"
              TransactionReference: "579"
            TransactionDetails:
              TotalAmount: 104.11
              Currency: EUR
          ReversedAmount: 104.11
          Receipt:
            - DocumentQualifier: CustomerReceipt
              OutputContent:
                MessageDestination: CardholderReceipt
                Format: SimpleText
                MessageContent: |
                  --------------------------------
                                  QA NIEXP
                            Chau. de Haecht 1442
                                1130 Brussels
                                --------------------------------
                  
                            ***Cardholder Receipt***
                            
                        Purchase
                        VISA CREDIT contactless
                        XXXXXXXXXXXX0119
                        Account Type:             Credit
                        
                        03.07.2024              14:16:23
                        Trm-Id:                 26197214
                        AID:              A0000000031010
                        Trx. Seq-Cnt:              79429
                        Trx. Ref-No:         19940829991
                        Auth. Code:               057737
                        Acq-Id:                999100022
                        
                        
                        Total-EFT EUR:             104.11
                        
                        Transaction OK
            - DocumentQualifier: CashierReceipt
              OutputContent:
                MessageDestination: MerchantReceipt
                Format: SimpleText
                MessageContent: |
                  --------------------------------
                                  QA NIEXP
                            Chau. de Haecht 1442
                                1130 Brussels
                                --------------------------------
                  
                        Purchase
                        VISA CREDIT contactless
                        XXXXXXXXXXXX0119
                        Account Type:             Credit
                        
                        03.07.2024              14:16:23
                        Trm-Id:                 26197214
                        Act-Id:                       40
                        AID:              A0000000031010
                        Trx. Seq-Cnt:              79429
                        Trx. Ref-No:         19940829991
                        Auth. Code:               057737
                        Acq-Id:                999100022
                        E4B00E9F1B979BCEF016662BF9C201D5
                                                            02/10
                                                            
                        
                        Total-EFT EUR:             104.11
                        
                        Transaction OK
        Response:
          Response: Success

```


### 1.13 Abort / cancel in-flight payment [VERIFIED]
`POST /api/v2/merchants/{umid}/terminals/{utid}/payments/abort`, body `SaleToPOIAbort`, `Header.MessageFunction: Abort`, `Abort.SystemAbort.ExchangeIdentification` = the ExchangeIdentification of the payment to abort, `AbortReason` any string 1..140 ("Abortion - AbortReason: is there a list of possible values, or is any text allowed? Yes any string is alowed."). HTTP 200 body is just `{"requestId": "..."}` when delivered; the real outcome of the aborted payment arrives on the payment's own response: "Aborted transactions now return ABRT/Aborted" i.e. `ResponseReason: Aborted`, `AdditionalResponseInformation: "WPI_ERR_COND_ABORTED:Payment aborted!"`. Abort of an idle terminal is ignored (WPI: `WPI_SVC_ABORT` returns success if nothing running). Release 2.0.0: "The app now sends an abort response to the caller whenever possible." Verbatim:
```yaml
AbortPaymentRequest:
  summary: Abort of Simple Payment request
  value:
    SaleToPOIAbort:
      Header:
        MessageFunction: Abort
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "4f49c4a7-ec12-5799-b562-8d7f5e04663b"
        CreationDateTime: "2020-05-04T18:14:51.0+01:00"
        InitiatingParty:
          Identification: SaleTermA
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
      Abort:
        Environment:
          POI:
            Identification:
              Identification: POITerm1
        SystemAbort:
          ExchangeIdentification: "550e8400-e29b-41d4-a716-446655440000"
          AbortReason: Customer error

```

```yaml
AbortAcknowledgement:
  summary: Abort acknowledged
  description: |
    Returned for the `200` response of the abort endpoint.
  value:
    requestId: "550e8400-e29b-41d4-a716-446655440000"

```


### 1.14 Transaction status / recovery [VERIFIED]
`POST .../status` (async) or `.../status/sync`, `SaleToPOIMessageStatusRequest`, `MessageFunction: MessageStatusRequest`, `StatusRequest.MessageStatusRequestData.ExchangeIdentification` = the ExchangeIdentification of the ORIGINAL request. Response `SaleToPOIMessageStatusResponse.StatusResponse.MessageStatusResponseData` holds `TransactionResponse.Response` plus `RepeatedPaymentResponse` (a full PaymentResponse incl. approval, POI id and receipts) or `RepeatedReversalResponse`. Spec: "Based on the original request type the response will have one of: RepeatedPaymentResponse: for previous PaymentRequest; RepeatedReversalResponse: for previous ReversalRequest". Use this after a sync timeout (HTTP 202), network loss, or crash. Idempotent resend of the same payment request with the same ExchangeIdentification also returns the cached response (7 days). Verbatim:
```yaml
ReferencedPaymentStatusRequest:
  summary: Status Request for Referenced Payment
  value:
    SaleToPOIMessageStatusRequest:
      Header:
        MessageFunction: MessageStatusRequest
        ProtocolVersion: "5.1-WL2.1.1"
        ExchangeIdentification: "d4e5f6a7-b8c9-4d0e-1f2a-3b4c5d6e7f8a"
        CreationDateTime: "2025-12-09T09:50:00.0+01:00"
        InitiatingParty:
          Identification: SaleTermA
          Type: Merchant
        SalesSystemInfo:
          IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
          SaleSoftware:
            - Type: "ECR"
              SubTypeInformation: "Checkout"
              Identification:
                ProviderIdentification: "YourSoftware"
                Identification: "YourPOS"
                SerialNumber: "SN-0001"
              Status:
                VersionNumber: "1.4.2"
        WebhookUrl: https://example.com/webhook?transactionId=d4e5f6a7-b8c9-4d0e-1f2a-3b4c5d6e7f8a
        NumberOfRetries: 3
      StatusRequest:
        Environment:
          POI:
            Identification:
              Identification: POITerm1
        MessageStatusRequestData:
          ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
          InitiatingParty:
            Identification: SaleTermA
            Type: Merchant

```

```yaml
ReferencedPaymentStatusResponse:
  summary: Status Response for Referenced Payment
  value:
    data:
      SaleToPOIMessageStatusResponse:
        Header:
          MessageFunction: MessageStatusResponse
          ProtocolVersion: "5.1-WL2.1.1"
          ExchangeIdentification: "d4e5f6a7-b8c9-4d0e-1f2a-3b4c5d6e7f8a"
          CreationDateTime: "2025-12-09T09:50:00.0+01:00"
          InitiatingParty:
            Identification: WL0015W90000001
            Type: Merchant
          SalesSystemInfo:
            IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
            SaleSoftware:
              - Type: "ECR"
                SubTypeInformation: "Checkout"
                Identification:
                  ProviderIdentification: "YourSoftware"
                  Identification: "YourPOS"
                  SerialNumber: "SN-0001"
                Status:
                  VersionNumber: "1.4.2"
          WebhookUrl: https://example.com/webhook?transactionId=d4e5f6a7-b8c9-4d0e-1f2a-3b4c5d6e7f8a
          NumberOfRetries: 3
        StatusResponse:
          Environment:
            Acquirer:
              Identification:
                Identification: "00000000002"
            Merchant:
              Identification:
                Identification: WL0015W90000001
            POI:
              Identification:
                Identification: "26197006"
          MessageStatusResponseData:
            ExchangeIdentification: "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d"
            InitiatingParty:
              Identification: SaleTermA
              Type: Merchant
            TransactionResponse:
              Response: Successful
            RepeatedPaymentResponse:
              SaleTransactionIdentification:
                TransactionDateTime: "2025-12-09T09:47:31+01:00"
                TransactionReference: R26197055
              POITransactionIdentification:
                TransactionDateTime: "2025-12-09T09:47:31+01:00"
                TransactionReference: "2;00000000002;24863174332;13126;010000000000224863174332;"
              RetailerPaymentResult:
                TransactionType: CardPayment
                RequestedTransaction:
                  TransactionType: CardPayment
                  TransactionIdentification:
                    TransactionDateTime: "2025-12-09T09:47:31+01:00"
                    TransactionReference: R26197055
                  TransactionDetails:
                    TotalAmount: 10.11
                    Currency: EUR
                TransactionResponse:
                  AuthorisationResult:
                    ResponseToAuthorisation:
                      Response: Approved
                    AuthorisationCode: "678803"
    requestId: "550e8400-e29b-41d4-a716-446655440000"

```

Second example with a Maestro card (`CardBrand: MAESTRO`, `ApplicationIdentifier: A0000000043060`) is `MessageStatusResponse`, spec lines 5932-6061.

### 1.15 Card Acquisition (read card first, then pay) [VERIFIED]
`ServiceContent: FinancialCardAcquisitionRequest`; FAQ: "The common use case is for cardholder identification without an additional transaction. We would recommend to use the normal payment transaction instead of using CardAcquisition unless your use case requests a two-step transaction." Response example:
```yaml
CardAcquisitionResponse:
  summary: Card Acquisition Response
  value:
    data:
      SaleToPOIServiceResponse:
        Header:
          MessageFunction: SaleFinancialServiceResponse
          ProtocolVersion: "5.1-WL2.1.1"
          ExchangeIdentification: "8b9c0d1e-2f3a-4b4c-5d6e-7f8a9b0c1d2e"
          CreationDateTime: "2026-03-31T10:00:01.0+01:00"
          InitiatingParty:
            Identification: WL000D5T0000004
            Type: Merchant
          SalesSystemInfo:
            IntegratorId: "9b2e6f1a1c3d4e5f8a7b0c1d2e3f4a5b"
            SaleSoftware:
              - Type: "ECR"
                SubTypeInformation: "Checkout"
                Identification:
                  ProviderIdentification: "YourSoftware"
                  Identification: "YourPOS"
                  SerialNumber: "SN-0001"
                Status:
                  VersionNumber: "1.4.2"
        ServiceResponse:
          Environment:
            Card:
              CardBrand: VISA
              MaskedPAN: XXXXXXXXXXXX0119
              ApplicationIdentifier: A0000000031010
            POI:
              Identification:
                Identification: "26197214"
          ServiceContent: FinancialCardAcquisitionResponse
          CardAcquisitionResponse:
            POITransactionIdentification:
              TransactionDateTime: "2026-03-31T10:00:01.0+01:00"
              TransactionReference: "2;00999100022;19940829991;79430;010099910002219940829991;"
            PaymentBrand: VISA
            CustomerLanguage: EN
          Response:
            Response: Successful
    requestId: "550e8400-e29b-41d4-a716-446655440000"

```


### 1.16 Async webhook flow [VERIFIED, overview-of-async-processing]
"ECR sends an asynchronous request to the Terminal API, targeting a specific terminal (UTID) and merchant (UMID). API does basic JSON validation and enqueues the work; responds 202 Accepted. Terminal processes the request. When finished, the platform sends the result of the payment operation using an HTTP POST request ... to your webhook URL. In the event of a failure to send the response to the webhook URL, the service will attempt to resend it a number of times equal to the value of NumberOfTimes (sic; the header field is NumberOfRetries)." Webhook requirements: "must be publicly reachable by the API service over the internet", HTTPS only, valid certificate chain, answer 20x. The webhook body is `{"data": <SaleToPOI...Response>, "requestId": "..."}`. Docs recommend async for production ("asynchronous requests are the preferred approach for production environments"). Consequence for an offline-first POS: webhook needs a public HTTPS backend of yours (e.g. your tsb-service-like cloud API) that relays to the POS, or use the sync endpoint and tolerate the 4-minute limit plus status-endpoint recovery.

### 1.17 Other facts worth knowing
- Release 1.4.4: "TAPI app now runs in the background automatically and remains active after device reboot."
- Release 1.4.5: "Persist the unprocessed messages with automatic resend on reconnect", "Implement a stateless abort broadcast to cancel in-flight requests", "Map NEXO AllowedEntryMode to WPI useManualPanKeyEntry".
- Release 1.4.6: structured JSON receipts, "Open the payment menu via API", skip terminal printing.
- Release 2.1.0 (2026-08-05): `AccessibilitySettings`, `ShowProcessingScreen`, TransactionReference validation.
- Admin requests (day end / reconciliation): `/reconciliation(/sync)`, `/admin(/sync)`: ACQI (acquirer init), TCFG (terminal config), payment menu, last day end, PaymentInformation (supported tickets, tip, cashback, `TerminalModel`).
- PCI: "No unmasked PCI-related data is accessible through the API".

---

## 2. Worldline C-TEP (CTEP) for Yomani / Yoximo in Belgium

### 2.1 Is the spec public?
No. [VERIFIED by absence + [NOT PUBLIC]]. I found no public C-TEP protocol document and no open-source C-TEP implementation on GitHub (searches for "ctep", "banksys", "yomani", "Easy Integrator" return only Odoo's driver wrappers and unrelated repos; `Portalum/Portalum.Zvt` is the unrelated German ZVT protocol). The only distributed implementation is Worldline's closed "Easy Integrator" C++ library, built as `libeasyctep.so` / `libeasyctep.dll`, which Odoo ships. The Belgian entry point for ECR integrators is:
- **ecrvendingcertifications-belgium@worldline.com** [VERIFIED]: stated on Worldline Belgium's blog https://worldline.com/nl-be/home/main-navigation/knowledge/knowledge-hub/blogs/2023/ecr-integration.html ("Integration Contact ... Email: ecrvendingcertifications-belgium@worldline.com"; the page says Worldline experts handle the integration incl. "compatibility verification with your specific payment terminal"; functions listed: amount reservation, QR code processing, eID card reading (loyalty), refunds to card, unattended/vending). The Worldline BE "Kassa-integratie" page (https://support.worldline.com/nl-be/home/merchants/product-support/terminals/cash-register-integration) is only an inquiry form and lists Bancontact, credit cards and E-voucher. Certification steps/fees are [NOT PUBLIC]; contact that mailbox.
- Yomani/Yoximo end of life [VERIFIED, https://www.firemane.com/newsroom/yomani-yoximo-end-of-life-benelux]: "Worldline discontinues hardware repairs and spare parts" on 31 December 2027; replacements are Ingenico AXIUM (Yomani -> AXIUM RX5000; Yoximo -> AXIUM DX8000 / DX6000 / DX4000), Android, ~70,000-100,000 legacy devices in BE/NL/LU (about two thirds BE). The page does not say whether Axium keeps C-TEP [INFERRED: Axium is Android/SmartPOS so Terminal API / WPI is the strategic path; the SmartPOS WPI doc lists `AcquirerProtocol` values including `CTAP`, so a CTAP-capable acquirer stack exists on SmartPOS].

### 2.2 Network role and port [VERIFIED by three independent sources]
The ECR is the TCP SERVER, the terminal is the TCP CLIENT (it dials out to the ECR/IoT host):
- Odoo docs https://www.odoo.com/documentation/18.0/applications/sales/point_of_sale/payment_methods/terminals/worldline.html : "Worldline payment terminals are only available in Belgium, the Netherlands and Luxembourg" (wording from fetch: only BE/NL/LU), "compatible with Worldline terminals that use the CTEP protocol (e.g., the Yomani XR and Yoximo terminals)". Terminal technician menu (password `1235789`): Change -> CTEP (as Protocol ECR) -> OK; Hostname = the IoT system's IP address entered in the terminal's TCP/IP settings; Port number: "enter 9001 (or 9050 for Windows) ... (ECR protocol SSL no)". The terminal then restarts. 9050 needs a Windows Firewall exception.
- Winbooks (Belgian accounting software) https://help.winbooks.be/space/HelpLogFr/1278150/Liaison+vers+le+terminal+de+paiement+Banksys+en+TCP%2FIP : the terminal "operates as a client, while the PC hosting the WWService functions as the server" ("Sélectionnez Client"), default port 9000 (per terminal; one distinct port per terminal when several share a server), server IP must be static, menu path "Stop -> OK -> Menu 3 -> Hardware Setting -> ECR Protocol (CTEP) -> ECR Physical Conf -> TCP/IP client mode, then entering the WWService machine's IP address and listening port"; "Port 6127 and all terminal ports must be open (TCP, inbound/outbound)".
- Lightspeed https://retail-support.lightspeedhq.com/hc/en-us/articles/228842807-Setting-up-a-Worldline-Yomani-terminal : ECR Protocol = CTEP, ECR Physical Configuration = TCP/IP, "Add ECR Device with iPad's IP address and port 9000", terminal firmware "TSR version 14.06.02 or later" (my fetch tool labelled the terminal "server" there; the configured address being the iPad's IP implies the terminal still dials the ECR; treat as [INFERRED consistent with the other two]).
- The binary itself exports `ect::makeTcpIpCTEPService(int, CTEPServiceListener&)`, `ctep_start_tcpip_service`, `ctep_createTcpIpService`, plus serial variants `ctep_start_serial_service(2)`: i.e. the ECR side opens a listening TCP (or serial) service and gets `onTerminalConnect/onTerminalDisconnect` events [INFERRED from exported symbol names via `strings`; I did not run or disassemble the library].
- Message framing on the wire: [NOT PUBLIC]. Not documented anywhere I could find.

### 2.3 Easy Integrator library (libeasyctep) [VERIFIED by Odoo source + file listing]
Odoo (community repo, file `addons/iot_drivers/iot_handlers/interfaces/ctep_interface.py`) downloads it at runtime:
```python
source_zip_name = "worldline-ctepv21_07.zip" if IS_RPI else "worldline-ctepv23_02_w.zip"
...
helpers.download_from_url(f"https://download.odoo.com/master/posbox/iotbox/{source_zip_name}", zip_path)
```
- `https://download.odoo.com/master/posbox/iotbox/worldline-ctepv21_07.zip` (4.25 MB, last-modified 2021-07-13) is publicly downloadable and contains: `ctep/libeasyctep.so` (119 KB, **ELF 32-bit ARM EABI5**, i.e. Raspberry Pi only), `ctep/lib/libeasyctepcpp.so` (3.1 MB, 32-bit ARM, built from `EasyCTEPCpp`, Jenkins job `l_easyintegrator-c_release_3.0.0`), and Worldline-patched Qt 5 libs (`libQt5CoreEik.so.5`, `libQt5NetworkEik.so.5`, `libQt5SerialPortEik.so.5`). `worldline-ctepv23_02_w.zip` is the Windows build (3.7 MB). No x86_64 Linux or aarch64/Android build is distributed there. Licensing terms: [NOT PUBLIC]; it is proprietary Worldline code redistributed by Odoo; get a licence through the certification process before shipping it.
- Exported plain-C wrapper (what Odoo's ctypes calls): `createCTEPManager`, `connectedTerminal`, `startTransaction`, `abortTransaction`, `lastTransactionStatus`. The underlying C API of `libeasyctepcpp.so` (symbol names only) includes `ctep_start_tcpip_service`, `ctep_stop_service`, `ctep_is_terminal_connected`, `ctep_get_connected_terminals`, `ctep_send_transaction`, `ctep_reset_transaction`, `ctep_get_recovery_files`, `ctep_set_service_settings`; C++ classes `ect::SaleTransaction`, `ect::SaleResult/SaleResultInfo` (methods `cardBrandName()`, `authorizedAmount()`), `ect::LastTransactionResult` (`saleSystemActionIdentifier()`, `error()`), `ect::CancelRetailTransaction`, `ECTSaleSystemActionIdentifier` ("the data of ECTSaleSystemActionIdentifier must contain 4 bytes"), strings "Bancontact EMV", "BANCONTACT/MCA or Maestro (after D- day)", `financialCounterCardBrandIdentifier`, `cardBrandIdentifiersFilter` [INFERRED from `strings` on the public zip].

Odoo driver, verbatim from https://github.com/odoo/odoo/blob/master/addons/iot_drivers/iot_handlers/drivers/worldline_driver.py (default branch is `20.0`; license NOASSERTION in GitHub metadata, Odoo's files are LGPL-3 per header "Part of Odoo. See LICENSE file"):
```python
class WorldlineDriver(CtypesTerminalDriver):
    interface = CTEPInterface

    def __init__(self, identifier, device):
        super().__init__(identifier, device, manufacturer="Worldline")

        # int startTransaction(
        self.terminal.startTransaction.argtypes = [
            ctypes.c_void_p,  # std::shared_ptr<ect::CTEPTerminal> trm if IS_RPI else CTEPManager* manager
            ctypes.c_char_p,  # char const* amount
            ctypes.c_char_p,  # char const* reference
            ctypes.c_ulong,  # unsigned long action_identifier
            ctypes.c_char_p,  # char* merchant_receipt
            ctypes.c_char_p,  # char* customer_receipt
            ctypes.c_char_p,  # char* card
            ctypes.c_char_p  # char* error
        ]

        # int abortTransaction(std::shared_ptr<ect::CTEPTerminal> trm if IS_RPI else CTEPManager* manager, char* error)
        self.terminal.abortTransaction.argtypes = [ctypes.c_void_p, ctypes.c_char_p]

    def process_transaction(self, transaction):
        ...
        transaction_amount = transaction['amount'] / 100
        transaction_action_identifier = transaction['actionIdentifier']
        ...
            result = self.terminal.startTransaction(
                device,  # std::shared_ptr<ect::CTEPTerminal> trm if IS_RPI else CTEPManager* manager
                ctypes.c_char_p(str(transaction_amount).encode('utf-8')),  # char const* amount
                ctypes.c_char_p(str(transaction_id).encode('utf-8')),  # char const* reference
                ctypes.c_ulong(transaction_action_identifier),  # unsigned long action_identifier
                merchant_receipt,  # char* merchant_receipt
                customer_receipt,  # char* customer_receipt
                card,  # char* card
                error_code,  # char* error
            )

            if result == 1:
                # Transaction successful
                return self.send_status(
                    response='Approved',
                    card=card.value.decode(),
                    transaction_id=transaction['actionIdentifier'],
                    request_data=transaction,
                )
            elif result == 0:
                # Transaction failed
                error_code = error_code.value.decode('utf-8')
                if error_code not in IGNORE_WORLDLINE_ERRORS:
                    error_msg = f'transaction #{transaction_id} error: {error_code}: {WORLDLINE_ERRORS.get(error_code, "Transaction Error")}'
                    return self.send_status(error=error_msg, request_data=transaction)
                # Transaction was cancelled
                else:
                    return self.send_status(stage='Cancel', request_data=transaction)
            elif result == -1:
                # Terminal disconnection, check status manually
                return self.send_status(disconnected=True, request_data=transaction)
```
Reading of this API [VERIFIED code, interpretation INFERRED]: `startTransaction(manager, amount_as_decimal_string_in_major_units e.g. "12.5", reference_string, 4-byte unsigned action_identifier, out merchant_receipt, out customer_receipt, out card, out error)` is a BLOCKING call (Odoo runs it on a worker thread) returning `1` approved / `0` failed (error code in `error`) / `-1` terminal disconnected mid-transaction. `abortTransaction(manager, error_out)` aborts. The `card` out-buffer holds the card brand name (the C++ `cardBrandName()`), but Odoo only passes it through, so the exact strings (e.g. for Bancontact) are unknown. Odoo ignores the receipts (both are filled; buffer size 10000 chars). The `action_identifier` (Odoo passes its POS payment id) is the key later returned by `lastTransactionStatus` (`saleSystemActionIdentifier`) so the ECR can recover an unknown outcome after a crash/disconnect. Buffer size constant: `CTYPES_BUFFER_SIZE = 10000`.

Interface code (verbatim excerpt) showing detection: `self.easy_ctep.createCTEPManager.restype = ctypes.c_void_p`; `self.easy_ctep.connectedTerminal.argtypes = [ctypes.c_void_p, ctypes.c_char_p, *extra_args]`; `get_devices()` calls `connectedTerminal(manager, terminal_id_buffer, ...)` every 10 s (`_loop_delay = 10`) and returns the terminal id string when connected.

C-TEP error codes (Odoo `WORLDLINE_ERRORS` verbatim subset; the full table is in `odoo/ctypes_terminal_driver.py` in the scratchpad; Odoo cites https://help.winbooks.be/space/HelpLogFr/1278150/Liaison+vers+le+terminal+de+paiement+Banksys+en+TCP%2FIP):
`'1802': 'Terminal is busy'`, `'1803': 'Timeout expired'`, `'1811': 'Technical problem'`, `'1822': 'Connection failure'`, `'2625': 'Corrupted message'`, `'2629': 'User cancellation'`, `'2631': 'Host cancellation'`, `'2632': 'Host error'`, `'2633': 'Operation already performed'`, `'2634': 'Operation busy'`, `'2635': 'Operation not performed'`, `'4200': 'Entered amount invalid'`, `'4201': 'Double operation'`, `'4202': 'Invalid currency'`, `'4205': 'Transaction refused by the terminal in EMV mode'`, `'4206': 'Transaction refused by the card in EMV mode'`, ... `'9002' .. '9006'` crypto faults. Ignored as user cancel: `'2628'` External Equipment Cancellation, `'2630'` Device Cancellation. Winbooks adds `0000` Positive message, `0001` Partial approval, `6005` No paper.

What Odoo does NOT expose (so unknown from public sources): refund / reversal / reconciliation (end-of-day) via C-TEP, Bancontact-specific brand strings, the terminal-side authorisation code, STAN/reference to store for fiscal ticket, partial approval handling.

### 2.4 Implementing C-TEP yourself
[NOT FEASIBLE from public docs]. Options: (a) obtain the spec + library via the certification contact above; (b) wrap `libeasyctep` (Linux ARM32 only as distributed by Odoo; ask Worldline for x86_64/aarch64 Linux and Android builds; Android would need NDK build of the Qt-based C++ library) behind a Rust FFI; (c) skip C-TEP and use Terminal API / WPI on Android terminals (strategic given Yomani/Yoximo EOL 2027-12-31).

---

## 3. WPI (Worldline Payment Interface) and Tap on Mobile app-to-app

### 3.1 Sources (public, readable without login even though the portal shows "Log-in" buttons; the Partner Center onboarding still needs a contract)
- https://docs.smartpos.worldline-solutions.com/SmartPOS/Partner-Center/WPI/index (overview)
- WPI 2.0 / 2.1 rev6 / 2.2 rev3 / 2.3 rev1: https://docs.smartpos.worldline-solutions.com/SmartPOS/Partner-Center/WPI/wpi-version-2-3-rev1 (and `...-2-2-rev3`, `...-2-1-rev6`, `...-2-0`)
- Tap on Mobile profile (v2.2.2): https://docs.smartpos.worldline-solutions.com/Tap-on-Mobile/Partner-Center/Android-Integration/wpi-2-2
- Tap on Mobile management interface WMI 1.0.3: https://docs.smartpos.worldline-solutions.com/Tap-on-Mobile/Partner-Center/Android-Integration/wmi
- ToM FAQ, what's new, test cards, terminal registration under `https://docs.smartpos.worldline-solutions.com/Tap-on-Mobile/...`
- SmartPOS FAQ: "WPI ... Worldline manages specification of WPI solution, its implementation must be done directly in the Payment Application that resides on the terminal. Therefore this implementation must by conducted by the vendor/manufacturer of given device." i.e. there is no WPI SDK/library to download; you speak raw Android intents.

### 3.2 Availability
- WPI overview: "WPI is currently available on the following devices offerred by Worldline: Ingenico VALINA, Castles Saturn 1F2, Ingenico AXIUM EX8000, Ingenico AXIUM DX8000. WPI is also available for smartphones, as a part of Tap on Mobile solution."
- Tap on Mobile for Android (https://docs.smartpos.worldline-solutions.com/Tap-on-Mobile/index): "available on Android smartphone or tablet devices with OS version 12 or higher, along with Google Mobile Services installed, NFC reader and internet access ... currently available in Australia, Austria, **Belgium**, Bulgaria, Croatia, Cyprus, Czech Republic, France, Germany, Hungary, Iceland, Italy, Luxembourg, The Netherlands, Poland, Portugal, Republic of Ireland, Slovenia, Slovakia, Spain, Sweden, Switzerland and in the United Kingdom."
- ToM FAQ: supported schemes "Visa, V Pay, Mastercard, Maestro, Debit MC, Visa Debit, Alipay+*, Wechat Pay*, Twint (Switzerland)*, Payconic (Belgium)* (*can not be tested in sandbox but only in production)". Device requirements: Android 12+, GMS, NFC, NOT rooted, "no overlaying applications or processes can run on the device", "Hardware-safe memory module". Release notes list "Technical support for Bancontact (fixed backend)" and "Support for sunmi v3 and other devices with reduced number of sensors" (what's-new page, older release). Contactless only: "Worldline Tap on Mobile only accepts contactless payments by card with contactless chip (no contactless magstripe), phone or wearable."
- Whether ToM accepts a Bancontact card in a Belgian merchant context: brand enum has `WPI_BRAND_NAME_BANCONTACT`; FAQ's scheme list does not name Bancontact explicitly (it names Maestro) [NOT confirmed; ask Worldline].
- Production package names (ToM FAQ): Worldline EU / CH `eu.softpos.softposwrapper.wl`; Payone `eu.softpos.softposwrapper.payone`; KB Smart `eu.softpos.softposwrapper.kb`; ANZ `eu.softpos.softposwrapper.wlanz`. Your POS package name must be whitelisted ("Error Message: Package not allowed: The business app package name is not known by Tap on Mobile backend ... whitelisted in development ... and in production ... via the tech support form"). Test app comes from a Google Drive link shared during onboarding (not Play Store). Backend test cards: amount `42.XX` triggers ISO response code XX (42.00 approved, 42.05 declined, 42.55 wrong PIN, ...).
- Requires partner onboarding: https://docs.smartpos.worldline-solutions.com/Tap-on-Mobile/become-a-partner ("Get in contact with our Partner Management team; Access Partner Center; Access our Sandbox Backoffice; Start an integration project").
- Operation modes (WMI): standalone (user registers ToM manually) vs integrated (your app registers/unregisters the terminal with intent `com.worldline.management.action.PROCESS_OPERATION`, extras `WMI_SERVICE_TYPE` (`WMI_SVC_CHECK_STATUS`, `WMI_SVC_REGISTER`, `WMI_SVC_AUTH_UNREGISTER`), `WMI_REQUEST`, `WMI_RESPONSE`, `SHOW_OVERLAY`); in integrated mode ToM binds to your package name and rejects WPI calls from other packages. ToM backend API (OAuth2) exists for terminal structure: Swagger at https://demo1.softpos.eu/v3/api-docs (from FAQ).

### 3.3 Intent contract [VERIFIED, WPI 2.3 rev1 and ToM 2.2.2]
Intent actions (WPI 2.3):
```
Financial   Display Action     com.worldline.payment.action.PROCESS_TRANSACTION   Process a financial transaction
Management  Display Action     com.worldline.payment.action.PROCESS_MANAGEMENT    Trigger payment solution managed actions
Information Background Action  com.worldline.payment.action.PROCESS_INFORMATION   Background management of payment solution specific information
```
(ToM 2.2.2 profile only has PROCESS_TRANSACTION and PROCESS_INFORMATION. WPI 2.3 background actions use a Messenger service: "The Message.what attribute of the Messenger Service should be set to the code 895349 for any WPI message. The Message.obj should be a bundle formatted just like the WPI Extras.")
Request extras (all String): `WPI_SERVICE_TYPE` (mandatory), `WPI_REQUEST` (JSON; mandatory for Financial), `WPI_VERSION` (mandatory; ToM sample uses "2.1"), `WPI_SESSION_ID` (mandatory, unique, "must not be reused for subsequent requests (except for the last transaction request as it is used to do the recovery)", "Any business application should store the WPI_SESSION_ID before sending the intent").
Response extras: `WPI_SERVICE_TYPE`, `WPI_RESPONSE` (JSON string), `WPI_VERSION`, `WPI_SESSION_ID` (the one you sent).
Kotlin from the ToM doc, verbatim:
```kotlin
val intent = Intent("com.worldline.payment.action.PROCESS_TRANSACTION").apply{flags += Intent.FLAG_ACTIVITY_REORDER_TO_FRONT}
...
private fun startTransactionIntent(transactionJson : String, serviceType : String) {
  val intent = Intent("com.worldline.payment.action.PROCESS_TRANSACTION")
  intent.putExtra("WPI_SERVICE_TYPE", serviceType )
  intent.putExtra("WPI_REQUEST", transactionJson )
  intent.putExtra("WPI_VERSION", "2.1")
  intent.putExtra("WPI_SESSION_ID",currentSession)
  launcher.launch(intent)   // ActivityResultContracts.StartActivityForResult
}
private fun handleTransactionResponse(intent: Intent) {
  val rawJsonResponse = intent.getStringExtra("WPI_RESPONSE")
}
```
"No new transaction should be initiated before the result of the previous is known. If the previous transaction status is unknown to the cash register, last transaction should be used to get it".
Service types (WPI 2.3): `WPI_SVC_PAYMENT`, `WPI_SVC_CANCEL_PAYMENT` (reversal), `WPI_SVC_REFUND` (mandatory for attended terminals), `WPI_SVC_PRE_AUTHORIZATION`, `WPI_SVC_CANCEL_PRE_AUTHORIZATION`, `WPI_SVC_UPDATE_PRE_AUTHORIZATION`, `WPI_SVC_CANCEL_UPDATE_PRE_AUTHORIZATION`, `WPI_SVC_PAYMENT_COMPLETION`, `WPI_SVC_CANCEL_PAYMENT_COMPLETION`, `WPI_SVC_PAYMENT_INSTRUMENT_RECOGNITION`, `WPI_SVC_FOLLOW_ON_CREDIT`, `WPI_SVC_FOLLOW_ON_PAYMENT`, `WPI_SVC_CANCEL_UNREFERENCED`, `WPI_SVC_PHONE_AUTHORIZED`, `WPI_SVC_FORCE_ACCEPTANCE`, `WPI_SVC_DEFERRED_PAYMENT_*`; Management: `WPI_SVC_PAYMENT_MENU`, `WPI_SVC_DAY_END`, `WPI_SVC_PAYMENT_PARAMETERIZATION`, `WPI_SVC_ACQUIRER_PARAMETERIZATION`, `WPI_SVC_PRINT_RECEIPT`, `WPI_SVC_ABORT` ("Abort the current ongoing financial transaction. If the transaction was successfully aborted or there was no running transaction WPI_RESULT_SUCCESS will be returned in all other cases WPI_RESULT_FAILURE."), `WPI_SVC_LAST_DAY_END`; Information: `WPI_SVC_LAST_TRANSACTION` (recovery by the ORIGINAL session id), `WPI_SVC_PAYMENT_INFORMATION` (supported services, tip, cashback, receipt widths, supported technologies, `acquirerProtocol` ...). The ToM profile supports only `WPI_SVC_PAYMENT`, `WPI_SVC_CANCEL_PAYMENT`, `WPI_SVC_REFUND`, `WPI_SVC_LAST_TRANSACTION`.

### 3.4 Request JSON [VERIFIED]
Payment (`WPI_SVC_PAYMENT`). Amounts are INTEGER MINOR UNITS here (unlike Terminal API): "Total payment amount as minor unit ... 11.91 must be sent as 1191 and the currency as EUR (tip amount is excluded)".
```json
{
 "currency": "EUR",
 "requestedAmount": 1022,
 "reference": "myRef_01"
}
```
Other optional fields (WPI 2.3 3.1.1): `tipAmount` (int), `cashbackAmount` (int), `customerLanguage` (ISO 639-1), `useManualPanKeyEntry` (bool), `receiptFormat` (array of FORMATTED | JSON; "EMPTY ARRAY" = payment app handles receipt as configured and shows its own confirmation screen; "Default is formatted. If an empty array is sent no receipt will be returned nor provided by the payment app."), `receiptDelegation` (bool, false = business app prints; ToM: ToM has no printer so it returns the receipt text), `receiptWidth` (int), `productSelection {productProvider, productDataId}` (meal vouchers etc.), `multiAccountIndex`, `accessibility`. `reference`: "only following characters are supported: ('a'..'z', 'A'..'Z', '0'..'9', hex 40 - hex FF)".
Reversal (`WPI_SVC_CANCEL_PAYMENT`): `{"paymentSolutionReference": "PaymentSolRef-013543-22234;kjhj3ll3jJHGGSk", "reference": "myRef_01"}`; "It is possible to reverse only last Payment transaction. Reversal does not need a card tapping". Refund (`WPI_SVC_REFUND`): `{"currency":"EUR","requestedAmount":"399","paymentSolutionReference":"PaymentSolRef-013543-22234-kjhj3ll3jJHGGSk","reference":"myRef_01"}`; "Refund requires card tapping"; WPI 2.3 adds `originalTransactionDate`, `rateReferenceIdentifier` for DCC.

### 3.5 Response JSON [VERIFIED field list, no raw JSON sample published; the example below is ASSEMBLED by me from the field table]
Fields (WPI 2.3 section 3.1 "Response"; ToM 2.2.2 section 3.4 is a subset): `result` (`WPI_RESULT_SUCCESS` | `WPI_RESULT_FAILURE`), `errorCondition` (`WPI_ERR_COND_NONE`, `_ABORTED`, `_BUSY`, `_CARD_READ_ERR`, `_CARD_REMOVED`, `_CARD_ALREADY_INSERTED`, `_USER_CANCEL`, `_USER_TIMEOUT`, `_HOST_REFUSAL`, `_NETWORK_ISSUE`, `_TRANSACTION_TIMEOUT`, `_ENCRYPTION_ISSUE`, `_INVALID_KEY`, `_INVALID_TRANSACTION_REQ`, `_INTERNAL`, `_INVALID_AMOUNT`, `_INVALID_CURRENCY`, `_APP_NOT_SUPPORTED`, `_MISSING_MANDATORY_PARAMETER`, `_GENERIC`, `_NOT_INITIALIZED`, `_WPI_VERSION_NOT_SUPPORTED`, `_SESSION_ID_ALREADY_IN_USE`, `_INVALID_PASSWORD`, `_RECEIPT_DELEGATION_NOT_SUPPORTED`, `_MANUAL_PAN_KEY_ENTRY_NOT_SUPPORTED`, `_CASHBACK_NOT_SUPPORTED`, `_TIP_*`, `_INVALID_AUTHORIZATION_CODE`, `_PRODUCT_NOT_SUPPORTED`, `_DAY_END_NOT_YET_PERFORMED`, `_VOICE_REFERRAL_REQUIRED`, `_SERVICE_NOT_SUPPORTED`), `remark` (English text, failures), `actionCode` (`WPI_ACTION_CODE_NONE`, `_ASK_LEGAL_IDENTIFICATION`, `_ASK_SIGNATURE`), `timestamp` (ISO 8601, from acquirer), `currency`, `authorizedAmount` (integer in 2.3; documented as String in ToM 2.2.2: parse both), `customerLanguage`, `brandName` (pre-defined), `applicationIdentifier` (AID), `applicationLabel`, `receipt` ({formatted:{merchant,client}} and/or {json:{...}}), `paymentSolutionReference` (string, needed for reversal/refund/pre-auth follow-ons; "can only be used on the same device"), `externalTransactionIdentifier(+Source)`, `acquirerIdentifier`, `merchantIdentifier`, `terminalIdentifier`, `authorizationCode` (ToM: "first 2 digits ... ISO response code ... XX ABCDEF"), `cashbackAmount`, `tipAmount`, `dcc*`, `entryMode` (WPI_ENTRY_MODE_MANUAL|MAGSTRIPE|CHIP|NFC|NFC_MIFARE|QR_CODE), `authorizationMode` (`WPI_AUTHORIZATION_MODE_ONLINE|OFFLINE`), `pan` (truncated, last 4), `token`, `onlineToken`, `expiryDate`, `cardholderVerificationMethod` (`WPI_CVM_NO_CVM|SIGNATURE|PIN_ONLINE|PIN_OFFLINE|CD_CVM|PIN_ONLINE_AND_SIGNATURE|PIN_OFFLINE_AND_SIGNATURE`), `cardDataInput` (`WPI_CARD_DATA_INPUT_MANUAL_ENTRY|PROXIMITY_ICC|PROXIMITY_MAGNETIC_STRIPE|ICC|EMV_FALLBACK|MAGNETIC_STRIPE|ALTERNATIVE_PAYMENT_METHOD|PAN_TOKEN|REFERENCE_BASED`), `surchargeAmount`, `phoneAuthorized`, `forcedAcceptance`, `reference` (echo), `productSelection`, `multiAccountIndex`.
Brand names (WPI 2.3 4.2.11, verbatim list): `WPI_BRAND_NAME_MASTERCARD, _MASTERCARD_DEBIT, _MAESTRO, _VISA, _VISA_DEBIT, _VISA_ELECTRON, _VPAY, _JCB, _AMERICAN_EXPRESS, _DINERS_CLUB, _DISCOVER, _CHINA_UNIONPAY, _LOCAL_CREDIT_CARD, _GIROCARD, _CARTE_BANCAIRE, _BANCONTACT, _LOCAL_DEBIT_CARD, _ALIPAY, _WECHAT_PAY, _TWINT, _PAYCONIQ, _LOCAL_QR_CODE_BRAND, _BLIK, _OTHER` ("If not possible to find the right match ... WPI_BRAND_NAME_OTHER ... In case of local brands, WPI_BRAND_NAME_LOCAL_DEBIT_CARD or WPI_BRAND_NAME_LOCAL_CREDIT_CARD shall be returned").
Assembled illustration (NOT a Worldline sample):
```json
{"result":"WPI_RESULT_SUCCESS","errorCondition":"WPI_ERR_COND_NONE","actionCode":"WPI_ACTION_CODE_NONE","timestamp":"2026-10-12T11:02:03+02:00","currency":"EUR","authorizedAmount":1022,"customerLanguage":"fr","brandName":"WPI_BRAND_NAME_BANCONTACT","applicationIdentifier":"...","applicationLabel":"...","paymentSolutionReference":"...","acquirerIdentifier":"...","merchantIdentifier":"...","terminalIdentifier":"...","authorizationCode":"00 123456","authorizationMode":"WPI_AUTHORIZATION_MODE_ONLINE","pan":"1234","cardholderVerificationMethod":"WPI_CVM_NO_CVM","cardDataInput":"WPI_CARD_DATA_INPUT_PROXIMITY_ICC","reference":"myRef_01","receipt":{"formatted":{"merchant":"...","client":"..."}}}
```

### 3.6 Constraints for a fiscal POS
- WPI can only be used by an Android app on the same device as the payment app. Not usable from Linux, nor from a POS on a different Android device than the terminal (for that use Terminal API, or on Valina/Axium run your POS app on the terminal itself).
- App to run on SmartPOS terminals must be uploaded to the SmartPOS Developer Center and signed/approved by Worldline ("Worldline will certify it with proper signature keys"); Worldline requires non-disturbance tests; partner contract required. For ToM: package whitelisting + sandbox access.
- Sunmi V3H: ToM release notes mention "Support for sunmi v3 and other devices with reduced number of sensors". Your Sunmi V3H handheld POS could therefore host ToM and call WPI [INFERRED from that single line; confirm the exact device model "V3H" is supported and PCI-listed; ToM forbids rooted devices and overlay apps].
- Receipts: ToM returns text; fiscal ticket must carry card/transaction data in your own layout; "WPI returns all fields needed to create a receipt".
- Idempotency/recovery: store `WPI_SESSION_ID` before launching; if your app dies, call `WPI_SVC_LAST_TRANSACTION` with that same session id.

---

## 4. Recommended reading order / decisions for the POS project
1. Contact terminalapi@worldline.com (Terminal API key, IntegratorId, test UMID/UTID, confirm Belgium + Bancontact + which terminals) AND ecrvendingcertifications-belgium@worldline.com (Belgian ECR certification; C-TEP spec/library licence; is Terminal API/WPI the certified path for Axium?). Ask the Terminal API team if the Terminal API app is available on Valina/Axium/Saturn (Belgian acquiring).
2. Build the Rust payment abstraction around a trait `PaymentTerminal { start(amount_cents, reference) -> Outcome; abort(); recover(reference) -> Outcome; refund(...); reverse(...) }` with three impls: `TerminalApiCloud` (HTTPS, reqwest-like; maps to sections 1.9-1.14), `WpiIntent` (Android JNI/Kotlin bridge; section 3), `Ctep` (FFI to libeasyctep, only if licensed; section 2).
3. For the Terminal API impl: use the sync endpoint first (simple), always generate a fresh UUIDv4 ExchangeIdentification per payment and persist it BEFORE the call (it is the idempotency key AND the status-lookup key AND the abort target); on HTTP 202/timeout/network error call `/status/sync` with that id; store `POITransactionIdentification.TransactionReference` as your refund/reversal reference; parse `Response` leniently (section 1.10).
4. Persist per payment for the fiscal record: `Card.CardBrand`, `ApplicationIdentifier`, `MaskedPAN`, `AuthorisationCode`, `POITransactionIdentification`, `CardDataEntryMode`, `Authentication[]`, receipts text, terminal id (`Environment.POI.Identification`), timestamp.

## 5. What could NOT be verified (honest gaps)
- Terminal API availability/rollout in Belgium and for which models (docs are silent; only indirect hints).
- Exact `CardBrand` string for Bancontact in Terminal API; whether partial approval returns the approved amount.
- Any certification fee/process for Terminal API (none documented); C-TEP certification steps and library licence (mailbox only).
- C-TEP wire format; refund/reversal/day-end via C-TEP; `libeasyctep` builds for x86_64 Linux / Android.
- Contactless indicator in the nexo response (only `CardDataEntryMode` enum, no Proximity value; WPI has `cardDataInput = PROXIMITY_ICC` and `entryMode = NFC`).
- Whether Sunmi V3H specifically is on the ToM supported list.
