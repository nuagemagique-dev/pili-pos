import { describe, expect, it } from 'vite-plus/test'
import {
  ERROR_MESSAGES,
  MESSAGES_EN,
  MESSAGES_ZH,
  POS_CHECK_MESSAGES,
  VENDOR_MESSAGES,
  fdmCode,
  translateFdmError,
  translateFdmErrorZh,
} from './fdmMessages'

describe('FDM messages', () => {
  it('have a text in every UI language', () => {
    const keys = [
      ...Object.keys(POS_CHECK_MESSAGES),
      ...Object.keys(ERROR_MESSAGES),
      ...Object.keys(VENDOR_MESSAGES),
    ]
    for (const key of keys) {
      expect(MESSAGES_EN[key], `${key}.en`).toMatch(/\S/u)
      expect(MESSAGES_ZH[key], `${key}.zh`).toMatch(/\S/u)
    }
    // Nothing in the other languages that French does not have.
    expect(Object.keys(MESSAGES_EN).sort()).toEqual([...keys].sort())
    expect(Object.keys(MESSAGES_ZH).sort()).toEqual([...keys].sort())
  })

  it('stay in French by default, the dossier wording', () => {
    expect(translateFdmError('FDM error: GraphQL error: FDM_LOCKED')).toBe(
      'Le FDM est verrouillé. Contactez votre technicien.',
    )
    expect(ERROR_MESSAGES.BUFFER_FULL).toBe('Le FDM est plein. Contactez votre technicien.')
  })

  it('speak the user language', () => {
    expect(translateFdmError('FDM error: GraphQL error: FDM_LOCKED', 'en')).toBe(
      'The FDM is locked. Contact your technician.',
    )
    expect(translateFdmErrorZh('FDM error: GraphQL error: FDM_LOCKED')).toBe(
      'FDM已锁定。请联系技术人员。',
    )
    expect(translateFdmError('FDM error: GraphQL error: NOP_FAILED', 'zh')).toBe(
      '与FDM的中间通信失败。',
    )
    expect(translateFdmError('FDM error: connection refused', 'en')).toBe(
      'Connection to the FDM lost. Check the network cable.',
    )
    expect(translateFdmError('FDM error: something odd', 'en')).toBe(
      'FDM error. Contact your technician.',
    )
    expect(translateFdmError('FDM error: Not a valid Token', 'en')).toBe(
      'The POS is not allowed to talk to the FDM.',
    )
  })

  it('say what the FDM answered, then that the same request goes again', () => {
    const raw = 'FDM error: FDM_ANSWER_PENDING|label=N|ticket=3|fdm=INTERNAL_ERROR|cause=x'
    expect(translateFdmError(raw, 'en')).toBe(
      'Technical error of the FDM. Contact your technician. The sale is not recorded yet: the next try sends the same request to the FDM again.',
    )
    expect(translateFdmError(raw)).toBe(
      "Erreur technique du FDM. Contactez votre technicien. La vente n'est pas encore enregistrée : le prochain essai envoie à nouveau la même demande au FDM.",
    )
    // No code of its own: the pending message.
    expect(translateFdmError('FDM error: FDM_ANSWER_PENDING|label=N|cause=timeout', 'en')).toBe(
      'The POS is waiting for the FDM answer to the previous operation. Check the connection and try again.',
    )
  })

  it('find the code for the technician', () => {
    expect(fdmCode('FDM error: GraphQL error: FDM_LOCKED')).toBe('FDM_LOCKED')
    expect(fdmCode(null)).toBeNull()
  })
})
