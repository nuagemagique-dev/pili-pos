// French messages for the FDM's error codes (certification manual §V),
// shown by the header indicator and wherever an FDM refusal is
// reported. The dossier's §V table is copied from this file.

// UX Guide §8.3: human-readable FDM error messages.
// Covers every "showPos != NEVER" code listed in the SCE 2.0
// certification manual §V (mandatory and optional displays).
export const ERROR_MESSAGES: Record<string, string> = {
  // Mandatory (M) - must be displayed on the POS
  BUFFER_FULL: 'Le FDM est plein. Contactez votre technicien.',
  FDM_LOCKED: 'Le FDM est verrouillé. Contactez votre technicien.',
  FDM_NOT_OPERATIONAL: "Le FDM ne fonctionne pas. Impossible d'enregistrer les ventes.",
  UNKNOWN_POS: "Cette caisse n'est pas reconnue par le FDM.",
  BUFFER_NEAR_FULL: 'Le FDM est presque plein. Programmez une intervention.',
  CLIENT_CERT_EXPIRED: 'Le certificat du FDM a expiré. Contactez votre technicien.',
  // Mandatory warnings of the POS description v2.2 tb_messages (not in
  // the manual's §V table): the identity configured on the POS does not
  // match the one the SPF gave the FDM.
  UPDATE_POS_VATNO:
    'Le numéro de TVA de la caisse ne correspond pas à celui du FDM. Contactez votre technicien.',
  UPDATE_POS_ESTNO:
    "Le numéro d'unité d'établissement de la caisse ne correspond pas à celui du FDM. Contactez votre technicien.",
  // Optional (O) - recommended display
  CLIENT_CERT_NEAR_EXPIRATION: 'Le certificat du FDM expire bientôt.',
  UNAUTHORIZED: "La caisse n'est pas autorisée à parler au FDM.",
  INVALID_REQUEST: 'Erreur de communication avec le FDM. Contactez votre technicien.',
  INTERNAL_ERROR: 'Erreur technique du FDM. Contactez votre technicien.',
  UNDEFINED_ERROR: 'Erreur indéfinie du FDM. Contactez votre technicien.',
  UNDEFINED_OTHER: 'Erreur du FDM. Contactez votre technicien.',
  RTC_SYNC_FAILED: "L'horloge du FDM n'a pas pu se synchroniser.",
  UPDATE_URLS_FAILED: 'Mise à jour des URLs du FDM échouée.',
  UPDATE_TRUST_CERT_FAILED: 'Mise à jour des certificats de confiance échouée.',
  UPDATE_TASK_LIST_FAILED: 'Téléchargement des tâches FDM échoué.',
  TASK_FEEDBACK_FAILED: "Le FDM n'a pas pu signaler le résultat d'une tâche.",
  NOP_FAILED: 'Communication intermédiaire avec le FDM échouée.',
  SERVER_CERT_RESOLVE_FAILED: 'Impossible de résoudre le certificat du serveur FDM.',
  TRANSACTION_UPLOAD_FAILED: 'Le FDM échoue à transmettre les transactions au SPF Finances.',
  INITIALIZATION_FAILED: "L'initialisation du FDM a échoué.",
}

// Refusals detected by the POS itself, not codes of the FDM (so not
// part of the §V table).
export const POS_CHECK_MESSAGES: Record<string, string> = {
  // A request was sent and its answer lost or inconsistent: the till
  // sends it again, unchanged, before recording anything else
  // (commands/signing.rs). First, as its cause may name another code.
  FDM_ANSWER_PENDING:
    "La caisse attend la réponse du FDM pour l'opération précédente. Vérifiez la connexion et réessayez.",
  // Said after the FDM's own message when it answered a sale with a
  // code that leaves the outcome unknown (INTERNAL_ERROR, ...): the
  // error carries `fdm=<code>` (see pendingFdmCode below).
  FDM_RETRY_SAME_REQUEST:
    "La vente n'est pas encore enregistrée : le prochain essai envoie à nouveau la même demande au FDM.",
  // The FDM answered, but not to the request sent: nothing was
  // recorded (pos_fiscal::response_check).
  FDM_RESPONSE_MISMATCH:
    'Réponse du FDM incohérente. Vente non enregistrée. Contactez votre technicien.',
  // The FDM's status says `initialized: false` without any message
  // (module2's online simulator always does). It still signs.
  FDM_NOT_INITIALIZED: "Le FDM n'est pas encore initialisé.",
  // HTTPS to the FDM failed on a certificate (pos_fiscal::fdm_tls):
  // its CA, or the client certificate it asks for.
  FDM_CERTIFICATE_REFUSED:
    'Connexion sécurisée au FDM refusée (certificat). Contactez votre technicien.',
}

// Refusals an FDM words without a code: module2 answers a missing or
// wrong bearer token with this bare message.
export const VENDOR_MESSAGES: Record<string, string> = {
  'Not a valid Token': ERROR_MESSAGES.UNAUTHORIZED,
}

// `FDM_ANSWER_PENDING|label=N|ticket=3|fdm=INTERNAL_ERROR|cause=...`:
// the code the FDM answered with, when it did answer.
const PENDING_WITH_CODE =
  /FDM_ANSWER_PENDING(?:\|(?!fdm=)[a-z]+=[^|]*)*\|fdm=(?<code>[A-Z][A-Z0-9_]*)/u

/** The FDM's code in a "request kept to send again" error, or null. */
export function pendingFdmCode(raw: string | null): string | null {
  return PENDING_WITH_CODE.exec(raw ?? '')?.groups?.code ?? null
}

export function translateFdmError(raw: string | null): string | null {
  if (raw === null || raw === '') return null
  // What the FDM said first, then that the same request goes again.
  const said = pendingFdmCode(raw)
  const saidText = said === null ? undefined : (ERROR_MESSAGES[said] ?? POS_CHECK_MESSAGES[said])
  if (saidText !== undefined && saidText !== '')
    return `${saidText} ${POS_CHECK_MESSAGES.FDM_RETRY_SAME_REQUEST}`
  for (const [code, msg] of Object.entries(POS_CHECK_MESSAGES)) {
    if (raw.includes(code)) return msg
  }
  for (const [code, msg] of Object.entries(ERROR_MESSAGES)) {
    if (raw.includes(code)) return msg
  }
  for (const [text, msg] of Object.entries(VENDOR_MESSAGES)) {
    if (raw.includes(text)) return msg
  }
  if (raw.includes('connect') || raw.includes('timeout')) {
    return 'Connexion perdue avec le FDM. Vérifiez le câble réseau.'
  }
  // UX Guide §8.3: no raw technical jargon - generic fallback
  return 'Erreur FDM. Contactez votre technicien.'
}

// Chinese line shown under the French §V message when the interface
// is in Chinese. The French text stays: it is the certified wording.
const MESSAGES_ZH: Record<string, string> = {
  FDM_ANSWER_PENDING: '收银机正在等待FDM对上一操作的回应。请检查连接后重试。',
  FDM_RETRY_SAME_REQUEST: '销售尚未登记：下次尝试将向FDM重新发送同一请求。',
  FDM_RESPONSE_MISMATCH: 'FDM回应不一致，销售未登记。请联系技术人员。',
  FDM_NOT_INITIALIZED: 'FDM尚未初始化。',
  FDM_CERTIFICATE_REFUSED: '与FDM的安全连接被拒绝（证书）。请联系技术人员。',
  UNAUTHORIZED: '收银机无权与FDM通信。',
  'Not a valid Token': '收银机无权与FDM通信。',
  BUFFER_FULL: 'FDM已满。请联系技术人员。',
  FDM_LOCKED: 'FDM已锁定。请联系技术人员。',
  FDM_NOT_OPERATIONAL: 'FDM无法工作，无法登记销售。',
  UNKNOWN_POS: 'FDM不认识这台收银机。',
  BUFFER_NEAR_FULL: 'FDM快满了。请安排维护。',
  CLIENT_CERT_EXPIRED: 'FDM证书已过期。请联系技术人员。',
  UPDATE_POS_VATNO: '收银机的增值税号与FDM不一致。请联系技术人员。',
  UPDATE_POS_ESTNO: '收银机的营业单位编号与FDM不一致。请联系技术人员。',
  CLIENT_CERT_NEAR_EXPIRATION: 'FDM证书即将过期。',
  TRANSACTION_UPLOAD_FAILED: 'FDM无法向财政部传送交易。请检查网络连接。',
}

export function translateFdmErrorZh(raw: string | null): string | null {
  if (raw === null || raw === '') return null
  const said = pendingFdmCode(raw)
  if (said !== null)
    return `${MESSAGES_ZH[said] ?? 'FDM错误。请联系技术人员。'} ${MESSAGES_ZH.FDM_RETRY_SAME_REQUEST}`
  for (const [code, msg] of Object.entries(MESSAGES_ZH)) {
    if (raw.includes(code)) return msg
  }
  if (raw.includes('connect') || raw.includes('timeout')) {
    return '与FDM的连接中断。请检查网线。'
  }
  return 'FDM错误。请联系技术人员。'
}

/** The FDM code in `raw`, for the technician (shown small). */
export function fdmCode(raw: string | null): string | null {
  if (raw === null || raw === '') return null
  const known = [...Object.keys(POS_CHECK_MESSAGES), ...Object.keys(ERROR_MESSAGES)]
  return known.find((code) => raw.includes(code)) ?? null
}
