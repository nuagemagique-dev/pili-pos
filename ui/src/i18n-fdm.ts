// The FDM's messages (certification manual §V, POS description v2.2
// tb_messages) and the POS's own FDM checks, in every UI language. Keyed
// by the FDM or POS code; read by utils/fdmMessages.ts. The French text is
// the wording shown first on the alert (FdmAlerts.vue), the user's
// language under it. Every entry has fr, en, zh.
import type { Messages } from './i18n'

export const fdmCodeMessages: Messages = {
  // Mandatory (M) - must be displayed on the POS
  BUFFER_FULL: {
    fr: 'Le FDM est plein. Contactez votre technicien.',
    en: 'The FDM is full. Contact your technician.',
    zh: 'FDM已满。请联系技术人员。',
  },
  FDM_LOCKED: {
    fr: 'Le FDM est verrouillé. Contactez votre technicien.',
    en: 'The FDM is locked. Contact your technician.',
    zh: 'FDM已锁定。请联系技术人员。',
  },
  FDM_NOT_OPERATIONAL: {
    fr: "Le FDM ne fonctionne pas. Impossible d'enregistrer les ventes.",
    en: 'The FDM is not working. Sales cannot be recorded.',
    zh: 'FDM无法工作，无法登记销售。',
  },
  UNKNOWN_POS: {
    fr: "Cette caisse n'est pas reconnue par le FDM.",
    en: 'The FDM does not know this POS.',
    zh: 'FDM不认识这台收银机。',
  },
  BUFFER_NEAR_FULL: {
    fr: 'Le FDM est presque plein. Programmez une intervention.',
    en: 'The FDM is almost full. Plan a service visit.',
    zh: 'FDM快满了。请安排维护。',
  },
  CLIENT_CERT_EXPIRED: {
    fr: 'Le certificat du FDM a expiré. Contactez votre technicien.',
    en: 'The FDM certificate has expired. Contact your technician.',
    zh: 'FDM证书已过期。请联系技术人员。',
  },
  // Mandatory warnings of the POS description v2.2 tb_messages (not in
  // the manual's §V table): the identity configured on the POS does not
  // match the one the SPF gave the FDM.
  UPDATE_POS_VATNO: {
    fr: 'Le numéro de TVA de la caisse ne correspond pas à celui du FDM. Contactez votre technicien.',
    en: 'The VAT number of the POS does not match the FDM. Contact your technician.',
    zh: '收银机的增值税号与FDM不一致。请联系技术人员。',
  },
  UPDATE_POS_ESTNO: {
    fr: "Le numéro d'unité d'établissement de la caisse ne correspond pas à celui du FDM. Contactez votre technicien.",
    en: 'The establishment unit number of the POS does not match the FDM. Contact your technician.',
    zh: '收银机的营业单位编号与FDM不一致。请联系技术人员。',
  },
  // Optional (O) - recommended display
  CLIENT_CERT_NEAR_EXPIRATION: {
    fr: 'Le certificat du FDM expire bientôt.',
    en: 'The FDM certificate expires soon.',
    zh: 'FDM证书即将过期。',
  },
  UNAUTHORIZED: {
    fr: "La caisse n'est pas autorisée à parler au FDM.",
    en: 'The POS is not allowed to talk to the FDM.',
    zh: '收银机无权与FDM通信。',
  },
  INVALID_REQUEST: {
    fr: 'Erreur de communication avec le FDM. Contactez votre technicien.',
    en: 'Communication error with the FDM. Contact your technician.',
    zh: '与FDM通信出错。请联系技术人员。',
  },
  INTERNAL_ERROR: {
    fr: 'Erreur technique du FDM. Contactez votre technicien.',
    en: 'Technical error of the FDM. Contact your technician.',
    zh: 'FDM技术错误。请联系技术人员。',
  },
  UNDEFINED_ERROR: {
    fr: 'Erreur indéfinie du FDM. Contactez votre technicien.',
    en: 'Undefined error of the FDM. Contact your technician.',
    zh: 'FDM未定义错误。请联系技术人员。',
  },
  UNDEFINED_OTHER: {
    fr: 'Erreur du FDM. Contactez votre technicien.',
    en: 'FDM error. Contact your technician.',
    zh: 'FDM错误。请联系技术人员。',
  },
  RTC_SYNC_FAILED: {
    fr: "L'horloge du FDM n'a pas pu se synchroniser.",
    en: 'The FDM clock could not synchronise.',
    zh: 'FDM时钟无法同步。',
  },
  UPDATE_URLS_FAILED: {
    fr: 'Mise à jour des URLs du FDM échouée.',
    en: 'Update of the FDM URLs failed.',
    zh: 'FDM网址更新失败。',
  },
  UPDATE_TRUST_CERT_FAILED: {
    fr: 'Mise à jour des certificats de confiance échouée.',
    en: 'Update of the trusted certificates failed.',
    zh: '信任证书更新失败。',
  },
  UPDATE_TASK_LIST_FAILED: {
    fr: 'Téléchargement des tâches FDM échoué.',
    en: 'Download of the FDM tasks failed.',
    zh: 'FDM任务下载失败。',
  },
  TASK_FEEDBACK_FAILED: {
    fr: "Le FDM n'a pas pu signaler le résultat d'une tâche.",
    en: 'The FDM could not report the result of a task.',
    zh: 'FDM无法报告任务结果。',
  },
  NOP_FAILED: {
    fr: 'Communication intermédiaire avec le FDM échouée.',
    en: 'Intermediate communication with the FDM failed.',
    zh: '与FDM的中间通信失败。',
  },
  SERVER_CERT_RESOLVE_FAILED: {
    fr: 'Impossible de résoudre le certificat du serveur FDM.',
    en: 'The FDM server certificate could not be resolved.',
    zh: '无法解析FDM服务器证书。',
  },
  TRANSACTION_UPLOAD_FAILED: {
    fr: 'Le FDM échoue à transmettre les transactions au SPF Finances.',
    en: 'The FDM fails to send the transactions to the FPS Finance.',
    zh: 'FDM无法向财政部传送交易。请检查网络连接。',
  },
  INITIALIZATION_FAILED: {
    fr: "L'initialisation du FDM a échoué.",
    en: 'The FDM initialisation failed.',
    zh: 'FDM初始化失败。',
  },
}

// Refusals detected by the POS itself, not codes of the FDM (so not part
// of the §V table), and the texts with no code.
export const fdmPosMessages: Messages = {
  // A request was sent and its answer lost or inconsistent: the till
  // sends it again, unchanged, before recording anything else
  // (commands/signing.rs). First, as its cause may name another code.
  FDM_ANSWER_PENDING: {
    fr: "La caisse attend la réponse du FDM pour l'opération précédente. Vérifiez la connexion et réessayez.",
    en: 'The POS is waiting for the FDM answer to the previous operation. Check the connection and try again.',
    zh: '收银机正在等待FDM对上一操作的回应。请检查连接后重试。',
  },
  // Said after the FDM's own message when it answered a sale with a code
  // that leaves the outcome unknown (INTERNAL_ERROR, ...).
  FDM_RETRY_SAME_REQUEST: {
    fr: "La vente n'est pas encore enregistrée : le prochain essai envoie à nouveau la même demande au FDM.",
    en: 'The sale is not recorded yet: the next try sends the same request to the FDM again.',
    zh: '销售尚未登记：下次尝试将向FDM重新发送同一请求。',
  },
  // The FDM answered, but not to the request sent: nothing was recorded
  // (pos_fiscal::response_check).
  FDM_RESPONSE_MISMATCH: {
    fr: 'Réponse du FDM incohérente. Vente non enregistrée. Contactez votre technicien.',
    en: 'Inconsistent FDM answer. Sale not recorded. Contact your technician.',
    zh: 'FDM回应不一致，销售未登记。请联系技术人员。',
  },
  // The FDM's status says `initialized: false` without any message
  // (module2's online simulator always does). It still signs.
  FDM_NOT_INITIALIZED: {
    fr: "Le FDM n'est pas encore initialisé.",
    en: 'The FDM is not initialised yet.',
    zh: 'FDM尚未初始化。',
  },
  // HTTPS to the FDM failed on a certificate (pos_fiscal::fdm_tls): its
  // CA, or the client certificate it asks for.
  FDM_CERTIFICATE_REFUSED: {
    fr: 'Connexion sécurisée au FDM refusée (certificat). Contactez votre technicien.',
    en: 'Secure connection to the FDM refused (certificate). Contact your technician.',
    zh: '与FDM的安全连接被拒绝（证书）。请联系技术人员。',
  },
}

/** The texts with no code: a lost connection, anything else. */
export const fdmFallbackMessages = {
  connection_lost: {
    fr: 'Connexion perdue avec le FDM. Vérifiez le câble réseau.',
    en: 'Connection to the FDM lost. Check the network cable.',
    zh: '与FDM的连接中断。请检查网线。',
  },
  other: {
    fr: 'Erreur FDM. Contactez votre technicien.',
    en: 'FDM error. Contact your technician.',
    zh: 'FDM错误。请联系技术人员。',
  },
} satisfies Messages
