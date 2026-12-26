import { usePosStore, type AppLanguage } from './stores/pos'
import { webshopMessages } from './i18n-webshop'
import { checkoutMessages } from './i18n-checkout'
import { reportsMessages } from './i18n-reports'
import { settingsMessages } from './i18n-settings'

export type Messages = Record<string, Record<AppLanguage, string>>

const coreMessages: Messages = {
  // OrderView
  tables: { fr: 'Tables', en: 'Tables', zh: '桌位' },
  reports: { fr: 'Rapports', en: 'Reports', zh: '报表' },
  config: { fr: 'Config', en: 'Config', zh: '设置' },
  logout: { fr: 'Sortir', en: 'Logout', zh: '退出' },

  table: { fr: 'Table', en: 'Table', zh: '桌' },

  // Cart
  order: { fr: 'Commande', en: 'Order', zh: '订单' },
  no_items: { fr: 'Aucun article', en: 'No items', zh: '暂无商品' },
  total: { fr: 'TOTAL', en: 'TOTAL', zh: '合计' },
  pay: { fr: 'PAYER', en: 'PAY', zh: '结账' },
  pre_bill: { fr: 'Addition', en: 'Bill', zh: '账单' },
  unpaid_close: {
    fr: 'Client parti sans payer',
    en: 'Customer left without paying',
    zh: '客人未付款离开',
  },
  unpaid_hint: {
    fr: 'La vente sera enregistrée sans paiement et son ticket imprimé. Confirmez avec votre PIN.',
    en: 'The sale will be recorded without payment and its ticket printed. Confirm with your PIN.',
    zh: '该销售将以未付款登记并打印票据。请输入PIN确认。',
  },
  unpaid_closed: {
    fr: 'Vente clôturée sans paiement',
    en: 'Sale closed without payment',
    zh: '销售已按未付款结束',
  },
  pre_bill_printed: {
    fr: 'Addition provisoire imprimée',
    en: 'Provisional bill printed',
    zh: '临时账单已打印',
  },
  pre_bill_failed: { fr: 'Addition non enregistrée', en: 'Bill not registered', zh: '账单未登记' },
  order_register_failed: {
    fr: 'Commande non enregistrée par le FDM',
    en: 'Order not registered by the FDM',
    zh: '订单未被FDM登记',
  },
  presence_failed: {
    fr: 'Pointage non enregistré',
    en: 'Clock-in/out not registered',
    zh: '打卡未登记',
  },
  presence_registered: {
    fr: 'Pointage enregistré',
    en: 'Clock-in registered',
    zh: '打卡已登记',
  },

  // Checkout
  cash: { fr: 'CASH', en: 'CASH', zh: '现金' },
  card: { fr: 'CARTE', en: 'CARD', zh: '刷卡' },
  meal_voucher: { fr: 'CHÈQUES-REPAS', en: 'MEAL VOUCHERS', zh: '餐券' },
  takeaways_open: { fr: 'À emporter en cours', en: 'Takeaways in progress', zh: '进行中的外带' },
  rest_to_pay: { fr: 'Reste à payer', en: 'Left to pay', zh: '剩余应付' },
  clear_payments: { fr: 'Annuler les parts', en: 'Cancel the parts', zh: '取消已录入的份额' },
  amount: { fr: 'Montant', en: 'Amount', zh: '金额' },
  amount_over_rest: {
    fr: 'Plus que le reste à payer',
    en: 'More than what is left to pay',
    zh: '超过剩余应付',
  },
  exact: { fr: 'Exact', en: 'Exact', zh: '刚好' },
  other: { fr: 'Autre', en: 'Other', zh: '其他' },
  clear: { fr: 'Effacer', en: 'Clear', zh: '清除' },
  validate: { fr: 'Valider', en: 'Confirm', zh: '确认' },
  card_wait: { fr: 'Encaisser sur le terminal', en: 'Process on terminal', zh: '请在终端上刷卡' },
  back: { fr: 'Retour', en: 'Back', zh: '返回' },
  open_price_title: { fr: 'Prix libre', en: 'Open price', zh: '自定价格' },
  // Favourites tab of the order screen (UX audit C12)
  favourites_tab: { fr: 'Favoris', en: 'Favourites', zh: '常用' },
  // Sold out ("Épuisé", V11-D16)
  soldout_mode: { fr: 'Épuisé', en: 'Sold out', zh: '售罄' },
  soldout_mode_hint: {
    fr: 'Touchez un produit pour changer sa disponibilité.',
    en: 'Tap a product to change its availability.',
    zh: '点击商品以更改其供应状态。',
  },
  soldout_badge: { fr: 'Épuisé', en: 'Sold out', zh: '售罄' },
  soldout_list_button: {
    fr: 'Produits épuisés ({n})',
    en: 'Sold-out products ({n})',
    zh: '售罄商品（{n}）',
  },
  soldout_list_title: { fr: 'Produits épuisés', en: 'Sold-out products', zh: '售罄商品' },
  soldout_list_empty: {
    fr: 'Aucun produit épuisé.',
    en: 'No sold-out product.',
    zh: '没有售罄商品。',
  },
  soldout_until_day: {
    fr: "Épuisé jusqu'à la fin de la journée",
    en: 'Sold out until the end of the day',
    zh: '售罄至营业日结束',
  },
  soldout_until_reenabled: {
    fr: "Épuisé jusqu'à réactivation",
    en: 'Sold out until re-enabled',
    zh: '售罄直至重新启用',
  },
  soldout_available: { fr: 'Disponible', en: 'Available', zh: '有货' },
  soldout_status_day: {
    fr: "Jusqu'à la fin de la journée ({time})",
    en: 'Until the end of the day ({time})',
    zh: '至营业日结束（{time}）',
  },
  soldout_status_reenabled: {
    fr: "Jusqu'à réactivation",
    en: 'Until re-enabled',
    zh: '直至重新启用',
  },
  soldout_reenable: { fr: 'Remettre en vente', en: 'Put back on sale', zh: '重新上架' },
  open_price_badge: { fr: 'Prix libre', en: 'Open price', zh: '自定价' },
  to_pay: { fr: 'À payer', en: 'To pay', zh: '应付' },
  received: { fr: 'Reçu', en: 'Received', zh: '收到' },
  change: { fr: 'Rendu', en: 'Change', zh: '找零' },
  processing_fdm: { fr: 'Communication FDM...', en: 'FDM communication...', zh: 'FDM通信中...' },
  finish: { fr: 'Terminer', en: 'Done', zh: '完成' },
  // No longer shown by the Vue checkout (the engine never signs without the
  // FDM), but still used by the Android checkout screen (CheckoutScreen.kt),
  // which takes its strings from this file.
  fdm_no_sig: {
    fr: 'FDM non connecté : ticket sans signature',
    en: 'FDM offline: ticket unsigned',
    zh: 'FDM未连接：票据无签名',
  },
  before_rounding: { fr: 'avant arrondi', en: 'before rounding', zh: '四舍五入前' },

  // Login / PIN
  login: { fr: 'Connexion', en: 'Login', zh: '登录' },
  pin_required: { fr: 'PIN requis', en: 'PIN required', zh: '需要PIN' },
  pin_wrong: { fr: 'PIN incorrect', en: 'Wrong PIN', zh: 'PIN错误' },
  pin_not_set_warning: {
    fr: "PIN non configuré : touchez votre nom en haut de l'écran",
    en: 'PIN not set: tap your name at the top of the screen',
    zh: '未设置PIN：请点击屏幕顶部的您的名字',
  },
  pin_enter: { fr: 'Saisir le PIN', en: 'Enter PIN', zh: '输入PIN' },
  pin_change: { fr: 'Changer mon PIN', en: 'Change my PIN', zh: '修改我的PIN' },
  // The user menu of the header and the language of each user (UX audit L1, R5)
  user_menu: { fr: 'Menu utilisateur', en: 'User menu', zh: '用户菜单' },
  user_menu_language: { fr: 'Ma langue', en: 'My language', zh: '我的语言' },
  lang_short_fr: { fr: 'FR', en: 'FR', zh: 'FR' },
  lang_short_zh: { fr: 'ZH', en: 'ZH', zh: 'ZH' },
  lang_short_en: { fr: 'EN', en: 'EN', zh: 'EN' },
  end_shift_confirm: {
    fr: 'Confirmer la fin de service ?',
    en: 'Confirm the end of shift?',
    zh: '确认下班？',
  },
  end_shift_action: { fr: 'Terminer le service', en: 'End shift', zh: '下班' },
  login_action: { fr: 'Se connecter', en: 'Log in', zh: '登录' },
  pin_changed: { fr: 'PIN modifié', en: 'PIN changed', zh: 'PIN已修改' },
  pin_confirm_current: {
    fr: 'Confirmez avec votre PIN actuel',
    en: 'Confirm with your current PIN',
    zh: '请输入您当前的PIN确认',
  },
  pin_confirm_manager: {
    fr: 'Confirmez avec votre PIN de gérant',
    en: 'Confirm with your manager PIN',
    zh: '请输入您的经理PIN确认',
  },

  // Remote support (commands/support.rs)
  support_title: { fr: 'Assistance à distance', en: 'Remote support', zh: '远程协助' },
  support_desc: {
    fr: "Démarre RustDesk : lisez au technicien l'ID et le mot de passe affichés. Arrêtez la session quand il a terminé.",
    en: 'Starts RustDesk: read the ID and password it shows to the technician. Stop the session when they are done.',
    zh: '启动RustDesk：将显示的ID和密码告诉技术人员。完成后请结束会话。',
  },
  support_start: { fr: 'Démarrer', en: 'Start', zh: '开始' },
  support_stop: { fr: 'Arrêter la session', en: 'Stop the session', zh: '结束会话' },
  support_running_since: {
    fr: 'En cours depuis {time} ({name})',
    en: 'Running since {time} ({name})',
    zh: '自{time}起进行中（{name}）',
  },
  support_not_installed: {
    fr: 'Non installée sur cette caisse',
    en: 'Not installed on this terminal',
    zh: '此收银机未安装',
  },
  support_banner_anonymous: {
    fr: 'Assistance à distance en cours',
    en: 'Remote support in progress',
    zh: '远程协助进行中',
  },
  support_banner: {
    fr: 'Assistance à distance en cours (démarrée par {name})',
    en: 'Remote support in progress (started by {name})',
    zh: '远程协助进行中（由{name}启动）',
  },
  support_started: {
    fr: 'Assistance à distance démarrée',
    en: 'Remote support started',
    zh: '远程协助已开始',
  },
  support_stopped: {
    fr: 'Assistance à distance arrêtée',
    en: 'Remote support stopped',
    zh: '远程协助已结束',
  },

  // Backend error codes (src-tauri/src/commands/errors.rs), shown by
  // utils/errorMessages.ts::describeError.
  err_failed: { fr: "L'opération a échoué.", en: 'The operation failed.', zh: '操作失败。' },
  err_unexpected: {
    fr: 'Erreur inattendue. Contactez votre technicien. ({detail})',
    en: 'Unexpected error. Contact your technician. ({detail})',
    zh: '意外错误，请联系技术人员。（{detail}）',
  },
  err_not_logged_in: {
    fr: 'Session fermée : reconnectez-vous.',
    en: 'Session closed: log in again.',
    zh: '会话已关闭：请重新登录。',
  },
  err_forbidden: {
    fr: 'Action réservée à un autre profil.',
    en: 'This action is reserved for another role.',
    zh: '此操作仅限其他角色。',
  },
  err_not_the_operator: {
    fr: "Action au nom d'un autre employé refusée.",
    en: 'Acting for another employee is refused.',
    zh: '不能以其他员工的名义操作。',
  },
  err_insz_invalid: { fr: 'INSZ invalide', en: 'Invalid INSZ', zh: 'INSZ无效' },
  err_user_unknown: { fr: 'Utilisateur inconnu', en: 'Unknown user', zh: '未知用户' },
  err_pin_required: { fr: 'PIN requis', en: 'PIN required', zh: '需要PIN' },
  err_pin_wrong: { fr: 'PIN incorrect', en: 'Wrong PIN', zh: 'PIN错误' },
  err_pin_locked: {
    fr: 'Trop de PIN incorrects : réessayez dans {seconds} s.',
    en: 'Too many wrong PINs: try again in {seconds} s.',
    zh: 'PIN错误次数过多：请{seconds}秒后重试。',
  },
  err_pin_format: {
    fr: 'Le PIN doit compter exactement 4 chiffres.',
    en: 'The PIN must be exactly 4 digits.',
    zh: 'PIN必须为4位数字。',
  },
  err_pin_setup_required: {
    fr: 'Un gérant doit choisir un PIN.',
    en: 'A manager must choose a PIN.',
    zh: '经理必须设置PIN。',
  },
  err_pin_already_set: {
    fr: 'Ce compte a déjà un PIN.',
    en: 'This account already has a PIN.',
    zh: '该账户已有PIN。',
  },
  err_first_pin_needs_manager: {
    fr: 'Un gérant doit choisir le PIN de ce compte dans Paramètres.',
    en: "A manager must set this account's PIN in Settings.",
    zh: '此账户的PIN须由经理在设置中设定。',
  },
  err_system_user: {
    fr: "L'identité système ne peut pas se connecter.",
    en: 'The system identity cannot log in.',
    zh: '系统身份无法登录。',
  },
  err_name_required: { fr: 'Nom requis', en: 'Name required', zh: '需要姓名' },
  err_role_invalid: { fr: 'Profil inconnu', en: 'Unknown role', zh: '未知角色' },
  err_deactivate_self: {
    fr: 'Vous ne pouvez pas vous désactiver vous-même.',
    en: 'You cannot deactivate yourself.',
    zh: '不能停用自己。',
  },
  err_presence_only_user: {
    fr: 'Employé enregistré pour la présence seulement : pas de connexion à la caisse',
    en: 'This employee is registered for presence only and cannot log in',
    zh: '该员工仅用于考勤，不能登录收银机',
  },
  err_presence_training: {
    fr: "Mode formation : le pointage d'un employé est impossible. Quittez le mode formation.",
    en: 'Training mode: an employee cannot be clocked in or out. Leave training mode.',
    zh: '培训模式下不能为员工打卡，请先退出培训模式。',
  },
  err_presence_self: {
    fr: 'Votre arrivée et votre départ se font à la connexion et par « Fin de service »',
    en: 'Your own clock-in and clock-out happen at login and with "End of shift"',
    zh: '您本人的上下班在登录时和"下班"时登记',
  },
  err_presence_already_in: {
    fr: 'Cet employé est déjà en service',
    en: 'This employee is already on shift',
    zh: '该员工已在岗',
  },
  err_sign_request_not_closable: {
    fr: "Le FDM n'a pas refusé cette demande assez de fois ({refusals} sur {needed}) : elle reste en attente",
    en: 'The FDM has not refused this request often enough ({refusals} of {needed}): it stays pending',
    zh: 'FDM 拒绝此请求的次数不足（{refusals}/{needed}）：请求仍在等待',
  },
  err_end_shift_other_session: {
    fr: "Un autre employé est connecté : verrouillez d'abord la caisse",
    en: 'Another employee is logged in: lock the till first',
    zh: '另一名员工已登录：请先锁定收银机',
  },
  err_presence_not_in: {
    fr: "Cet employé n'est pas en service",
    en: 'This employee is not on shift',
    zh: '该员工不在岗',
  },
  err_shift_left_at_invalid: {
    fr: "Heure de départ : après l'arrivée, avant la fin de cette journée",
    en: 'Departure time: after the arrival, before the end of that day',
    zh: '下班时间：须在到岗之后、当天营业结束之前',
  },
  badge_link: { fr: 'Lier un badge', en: 'Link a badge', zh: '绑定工牌' },
  badge_revoke: { fr: 'Retirer le badge', en: 'Remove the badge', zh: '解除工牌' },
  badge_revoke_confirm: {
    fr: 'Retirer le badge de {name} ?',
    en: "Remove {name}'s badge?",
    zh: '解除 {name} 的工牌？',
  },
  badge_linked_on: {
    fr: 'Badge lié le {date}',
    en: 'Badge linked on {date}',
    zh: '工牌绑定于 {date}',
  },
  badge_none_label: { fr: 'Aucun badge', en: 'No badge', zh: '无工牌' },
  badge_present_for: {
    fr: 'Présentez le badge de {name}',
    en: "Present {name}'s badge",
    zh: '请出示 {name} 的工牌',
  },
  badge_capture_timeout: { fr: 'Aucun badge présenté', en: 'No badge presented', zh: '未出示工牌' },
  badge_linked_done: {
    fr: 'Badge lié · {name}',
    en: 'Badge linked · {name}',
    zh: '工牌已绑定 · {name}',
  },
  badge_revoked_done: {
    fr: 'Badge retiré · {name}',
    en: 'Badge removed · {name}',
    zh: '工牌已解除 · {name}',
  },
  badge_log_link: { fr: 'Badge lié', en: 'Badge linked', zh: '绑定工牌' },
  badge_log_revoke: { fr: 'Badge retiré', en: 'Badge removed', zh: '解除工牌' },
  badge_log_settings: { fr: 'Réglages modifiés', en: 'Settings changed', zh: '设置已修改' },
  badge_clock_in: {
    fr: 'Arrivée · {name} · {time}',
    en: 'Clock-in · {name} · {time}',
    zh: '上班 · {name} · {time}',
  },
  badge_clock_out: {
    fr: 'Départ · {name} · {time}',
    en: 'Clock-out · {name} · {time}',
    zh: '下班 · {name} · {time}',
  },
  badge_presence_failed: {
    fr: 'Pointage refusé · {name} : {error}',
    en: 'Clock-in or out refused · {name}: {error}',
    zh: '打卡失败 · {name}：{error}',
  },
  login_badge_hint: {
    fr: 'Ou présentez votre badge',
    en: 'Or present your badge',
    zh: '或出示您的工牌',
  },
  end_shift_badge_hint: {
    fr: 'Présentez votre badge pour terminer le service',
    en: 'Present your badge to end your shift',
    zh: '出示工牌以结束上班',
  },
  err_badge_reader_off: {
    fr: 'Le lecteur de badges est désactivé',
    en: 'The badge reader is off',
    zh: '工牌读卡器已关闭',
  },
  err_badge_token_invalid: {
    fr: 'Badge illisible : présentez-le de nouveau',
    en: 'Badge not readable: present it again',
    zh: '无法读取工牌，请重新出示',
  },
  err_badge_key_unavailable: {
    fr: "Clé des badges inaccessible : contactez l'assistance",
    en: 'Badge key unavailable: contact support',
    zh: '工牌密钥不可用，请联系技术支持',
  },
  err_badge_unknown: { fr: 'Badge inconnu', en: 'Unknown badge', zh: '未知工牌' },
  err_badge_revoked: {
    fr: 'Badge retiré : demandez un nouveau badge au Gérant',
    en: 'Badge removed: ask the manager for a new one',
    zh: '工牌已解除，请向经理申请新工牌',
  },
  err_badge_in_use: {
    fr: 'Ce badge est déjà lié à un autre employé',
    en: 'This badge is already linked to another employee',
    zh: '该工牌已绑定其他员工',
  },
  err_badge_already_linked: {
    fr: "Cet employé a déjà un badge : retirez-le d'abord",
    en: 'This employee already has a badge: remove it first',
    zh: '该员工已有工牌，请先解除',
  },
  err_badge_none: {
    fr: "Cet employé n'a pas de badge",
    en: 'This employee has no badge',
    zh: '该员工没有工牌',
  },
  err_badge_settings_invalid: {
    fr: 'Réglages du lecteur de badges invalides',
    en: 'Invalid badge reader settings',
    zh: '工牌读卡器设置无效',
  },
  err_deactivate_on_shift: {
    fr: "Cet employé est en service : enregistrez d'abord son départ",
    en: 'This employee is on shift: clock them out first',
    zh: '该员工在岗，请先登记下班',
  },
  err_operator_invalid: {
    fr: 'Employé invalide : reconnectez-vous.',
    en: 'Invalid employee: log in again.',
    zh: '员工无效：请重新登录。',
  },
  err_dine_in_needs_table: {
    fr: "Une commande sur place a besoin d'une table.",
    en: 'A dine-in order needs a table.',
    zh: '堂食订单需要桌号。',
  },
  err_takeaway_has_no_table: {
    fr: "Une commande à emporter n'a pas de table.",
    en: 'A takeaway order has no table.',
    zh: '外带订单没有桌号。',
  },
  err_table_plan_invalid: {
    fr: 'Écrivez les tables comme ceci : 1-12, 20-25 ou avec des zones A 1-20, B 21-40 (de 1 à 999, 200 tables au plus, un numéro dans une seule zone). Noms des zones : A · Salle, B · Terrasse.',
    en: 'Write the tables like this: 1-12, 20-25, or with zones A 1-20, B 21-40 (1 to 999, at most 200 tables, a number in one zone only). Zone names: A · Room, B · Terrace.',
    zh: '请按此格式填写桌位：1-12, 20-25，或带区域 A 1-20, B 21-40（1至999，最多200张桌，一个号码只能属于一个区域）。区域名称：A · 大厅，B · 露台。',
  },
  err_alerts_invalid: {
    fr: 'Réglage des alertes invalide : {field}.',
    en: 'Invalid alert setting: {field}.',
    zh: '警报设置无效：{field}。',
  },
  err_alerts_token_missing: {
    fr: "Le jeton du robot Telegram n'est pas configuré sur cette caisse (section alerts de pos.json).",
    en: 'The Telegram bot token is not configured on this till (alerts section of pos.json).',
    zh: '此收银机未配置 Telegram 机器人令牌（pos.json 的 alerts 部分）。',
  },
  err_alerts_send_failed: {
    fr: "Le message n'est pas parti : {detail}",
    en: 'The message was not sent: {detail}',
    zh: '消息未发送：{detail}',
  },
  err_quantity_positive: {
    fr: "La quantité doit être d'au moins 1.",
    en: 'The quantity must be at least 1.',
    zh: '数量至少为1。',
  },
  err_order_not_open: {
    fr: 'Cette commande est déjà clôturée.',
    en: 'This order is already closed.',
    zh: '该订单已结束。',
  },
  err_price_positive: {
    fr: 'Saisissez un prix supérieur à zéro.',
    en: 'Enter a price greater than zero.',
    zh: '请输入大于零的价格。',
  },
  err_fixed_price: {
    fr: 'Le produit {product} a un prix fixe.',
    en: 'Product {product} has a fixed price.',
    zh: '商品{product}为固定价格。',
  },
  err_product_unavailable: {
    fr: "Le produit {product} n'est pas disponible.",
    en: 'Product {product} is not available.',
    zh: '商品{product}不可用。',
  },
  err_sales_report_range_invalid: {
    fr: 'Choisissez des dates valables : la fin ne précède pas le début, et la période ne dépasse pas 92 jours.',
    en: 'Choose valid dates: the end is not before the start, and the range is at most 92 days.',
    zh: '请选择有效日期：结束日期不早于开始日期，且不超过92天。',
  },
  err_product_sold_out: {
    fr: 'Ce produit est épuisé.',
    en: 'This product is sold out.',
    zh: '该商品已售罄。',
  },
  err_menu_invalid: {
    fr: 'Valeur invalide dans la carte : {field}.',
    en: 'Invalid value in the menu: {field}.',
    zh: '菜单中的值无效：{field}。',
  },
  err_menu_not_found: {
    fr: "Cet élément de la carte n'existe plus.",
    en: 'This menu entry no longer exists.',
    zh: '该菜单项已不存在。',
  },
  err_menu_parent_fixed: {
    fr: "Un groupe d'options reste sur son produit et une option dans son groupe : créez-en un nouveau à la place.",
    en: 'An option group stays on its product and an option in its group: create a new one instead.',
    zh: '选项组不能移到其他商品，选项也不能移到其他组：请改为新建。',
  },
  err_menu_changed_meanwhile: {
    fr: 'Cet élément a été modifié entre-temps (tableau de bord) : la fiche est rechargée, refaites votre changement.',
    en: 'This entry was changed meanwhile (dashboard): the form is reloaded, make your change again.',
    zh: '该菜单项已被他处修改（后台）：已重新加载，请重新修改。',
  },
  err_line_not_found: {
    fr: "Cette ligne n'existe plus.",
    en: 'This line no longer exists.',
    zh: '该行已不存在。',
  },
  err_bill_split_invalid: {
    fr: 'Choisissez au moins un plat et laissez-en au moins un sur la table. Pour tout payer, encaissez la table.',
    en: 'Pick at least one dish and leave at least one on the table. To pay everything, check out the table.',
    zh: '请至少选择一道菜，并至少在桌上保留一道。如需全部付款，请直接结账整桌。',
  },
  err_bill_split_open: {
    fr: "Une addition séparée de cette table attend son paiement. Ouvrez l'encaissement de la table pour la terminer.",
    en: 'A separate bill of this table is waiting for its payment. Open the checkout of the table to finish it.',
    zh: '这张桌子有一张单独账单等待付款。请打开该桌的结账页面完成付款。',
  },
  err_bill_split_not_a_table: {
    fr: "Seule l'addition d'une table peut être partagée en plusieurs tickets.",
    en: 'Only the bill of a table can be split into several tickets.',
    zh: '只有堂食桌的账单可以分成多张小票。',
  },
  err_table_transfer_same_table: {
    fr: 'La commande est déjà à cette table.',
    en: 'The order is already at this table.',
    zh: '订单已在这张桌子上。',
  },
  err_table_transfer_target_busy: {
    fr: 'Cette table a déjà une commande en cours : choisissez une table libre.',
    en: 'This table already has an open order: pick a free table.',
    zh: '这张桌子已有进行中的订单：请选择空桌。',
  },
  err_table_transfer_not_moved: {
    fr: "Le transfert est enregistré mais une commande a été ouverte entre-temps sur la table cible : la commande reste sur sa table d'origine. Choisissez une autre table.",
    en: 'The transfer is recorded but an order was opened on the target table meanwhile: the order stays on its original table. Pick another table.',
    zh: '转台已记录，但目标桌在此期间已有订单：订单保留在原桌。请选择其他桌。',
  },
  err_table_transfer_target_invalid: {
    fr: "Cette table n'existe pas dans le plan de salle.",
    en: 'This table is not in the floor plan.',
    zh: '这张桌子不在餐厅布局中。',
  },
  err_table_transfer_not_a_table: {
    fr: 'Seule une commande en salle peut changer de table.',
    en: 'Only a dine-in order can change table.',
    zh: '只有堂食订单才能换桌。',
  },
  err_discount_already_applied: {
    fr: "Une remise s'applique déjà : retirez-la d'abord.",
    en: 'A discount already applies: remove it first.',
    zh: '已有折扣：请先取消。',
  },
  err_discount_none: {
    fr: 'Aucune remise à retirer.',
    en: 'No discount to remove.',
    zh: '没有可取消的折扣。',
  },
  err_discount_invalid: {
    fr: "Remise non valable : pourcentage de 1 à 99, ou montant jusqu'au total.",
    en: 'Invalid discount: a percent from 1 to 99, or an amount up to the total.',
    zh: '折扣无效：百分比为 1 至 99，或不超过总额的金额。',
  },
  err_discount_reason_invalid: {
    fr: 'Choisissez le motif de la remise.',
    en: 'Choose the reason for the discount.',
    zh: '请选择折扣原因。',
  },
  err_discount_online_order: {
    fr: 'Une commande en ligne a ses propres remises : aucune remise en caisse.',
    en: 'An online order has its own discounts: none at the till.',
    zh: '在线订单有自己的折扣：不能在收银台打折。',
  },
  err_note_too_long: {
    fr: 'Note trop longue : 60 caractères au plus.',
    en: 'Note too long: 60 characters at most.',
    zh: '备注太长：最多60个字符。',
  },
  err_favourites_invalid: {
    fr: "Ce produit n'existe pas dans la carte.",
    en: 'This product is not in the menu.',
    zh: '菜单中没有这个商品。',
  },
  err_favourites_too_many: {
    fr: 'Trop de favoris : {max} au plus.',
    en: 'Too many favourites: {max} at most.',
    zh: '常用菜品太多：最多{max}个。',
  },
  err_fdm_token_invalid: {
    fr: 'Jeton du FDM refusé : 16 à 256 lettres, chiffres ou tirets, sans espace.',
    en: 'FDM token refused: 16 to 256 letters, digits or dashes, no space.',
    zh: 'FDM 令牌无效：16 到 256 个字母、数字或连字符，不含空格。',
  },
  err_staff_switch_off: {
    fr: "Le changement de personne d'un appui est désactivé dans les réglages.",
    en: 'Switching staff with one tap is off in the settings.',
    zh: '设置中未开启一键切换员工。',
  },
  err_staff_switch_payment: {
    fr: "Un paiement par carte n'est pas terminé : terminez-le avant de changer de personne.",
    en: 'A card payment is not finished: finish it before switching staff.',
    zh: '银行卡付款尚未完成：请先完成再切换员工。',
  },
  err_quick_notes_too_many: {
    fr: 'Trop de notes rapides : {max} au plus.',
    en: 'Too many quick notes: {max} at most.',
    zh: '快捷备注太多：最多{max}条。',
  },
  err_service_settings_invalid: {
    fr: "Temps d'attente : 0 (jamais) ou entre {min} et {max} minutes.",
    en: 'Waiting time: 0 (never) or between {min} and {max} minutes.',
    zh: '等待时间：0（从不）或{min}到{max}分钟。',
  },
  err_slip_printers_invalid: {
    fr: 'Vérifiez les imprimantes : chacune a un nom différent et une adresse sans espace.',
    en: 'Check the printers: each needs its own name and an address without spaces.',
    zh: '请检查打印机：每台需要不同的名称和不含空格的地址。',
  },
  err_slip_not_printed: {
    fr: 'Un bon cuisine n’est pas sorti. Touchez le voyant Cuisine pour le réimprimer.',
    en: 'A kitchen slip did not print. Tap the Kitchen light to print it again.',
    zh: '有厨房小票未打印。点击“厨房”指示灯重新打印。',
  },
  err_note_unprintable: {
    fr: "La note a un caractère que l'imprimante de cuisine ne sait pas imprimer (lettres, chiffres et accents seulement).",
    en: 'The note has a character the kitchen printer cannot print (letters, digits and accents only).',
    zh: '备注含有厨房打印机无法打印的字符（仅限字母、数字和重音符号）。',
  },
  err_line_has_price_changes: {
    fr: 'Cette ligne a une remise : retirez-la avant de changer la quantité.',
    en: 'This line has a discount: remove it before changing the quantity.',
    zh: '此行有折扣：请先取消再修改数量。',
  },
  err_payment_correction_not_a_sale: {
    fr: 'Seul un ticket de vente peut être corrigé.',
    en: 'Only a sale ticket can be corrected.',
    zh: '只能更正销售小票。',
  },
  err_payment_correction_training: {
    fr: "Une vente d'entraînement se corrige en mode entraînement, une vente réelle hors entraînement.",
    en: 'A training sale is corrected in training mode, a real sale outside it.',
    zh: '培训销售只能在培训模式下更正，真实销售则不能。',
  },
  err_payment_correction_period_closed: {
    fr: 'Cette vente appartient à une journée déjà clôturée (rapport Z).',
    en: 'This sale belongs to a day already closed (Z report).',
    zh: '此销售属于已结账（Z报表）的日期。',
  },
  err_payment_correction_unpaid: {
    fr: "Cette vente n'a pas été payée : aucun paiement à corriger.",
    en: 'This sale was not paid: no payment to correct.',
    zh: '此销售未付款：没有可更正的付款。',
  },
  err_payment_correction_online: {
    fr: 'Une commande en ligne est payée par la plateforme : son paiement ne se corrige pas ici.',
    en: 'An online order is paid through the platform: its payment is not corrected here.',
    zh: '在线订单由平台收款：不能在此更正。',
  },
  err_payment_correction_refunded: {
    fr: 'Cette vente a été remboursée (en tout ou en partie) : son paiement ne peut plus être corrigé.',
    en: 'This sale was refunded (in whole or in part): its payment can no longer be corrected.',
    zh: '此销售已退款（全部或部分）：不能再更正付款。',
  },
  err_payment_correction_already_done: {
    fr: 'Le paiement de cette vente a déjà été corrigé une fois.',
    en: "This sale's payment was already corrected once.",
    zh: '此销售的付款已更正过一次。',
  },
  err_payment_correction_bad_line: {
    fr: "Cette ligne de paiement n'existe pas.",
    en: 'This payment line does not exist.',
    zh: '此付款行不存在。',
  },
  err_payment_correction_terminal_card: {
    fr: 'Une carte prise sur le terminal lié ne peut pas être corrigée.',
    en: 'A card taken on the linked terminal cannot be corrected.',
    zh: '通过关联终端刷的卡不能更正。',
  },
  err_payment_correction_same_method: {
    fr: 'Choisissez un autre moyen de paiement que celui de la ligne.',
    en: "Choose a payment method other than the line's.",
    zh: '请选择与该行不同的付款方式。',
  },
  err_payment_correction_method: {
    fr: "Ce moyen de paiement n'est pas accepté en caisse (espèces, carte, chèques-repas).",
    en: 'This payment method is not taken at the till (cash, card, meal vouchers).',
    zh: '收银台不接受此付款方式（现金、银行卡、餐券）。',
  },
  err_payment_correction_gift_voucher: {
    fr: 'Un paiement par bon cadeau ne peut pas être corrigé : il a débité le bon.',
    en: 'A gift voucher payment cannot be corrected: it debited the voucher.',
    zh: '礼品券付款不能更正：它已从礼品券中扣除。',
  },
  err_payment_correction_rounding: {
    fr: "Cette correction demanderait un arrondi : elle n'est pas possible pour cette vente.",
    en: 'This correction would need rounding: it is not possible for this sale.',
    zh: '此更正需要四舍五入：此销售无法更正。',
  },
  err_order_no_lines: { fr: 'La commande est vide.', en: 'The order is empty.', zh: '订单为空。' },
  err_payment_invalid: {
    fr: 'Paiement non valable : vérifiez les montants.',
    en: 'Invalid payment: check the amounts.',
    zh: '付款无效：请检查金额。',
  },
  err_payment_exceeds_total: {
    fr: 'Les paiements dépassent le total.',
    en: 'The payments exceed the total.',
    zh: '付款超过总额。',
  },
  err_payment_incomplete: {
    fr: 'Il reste un montant à payer.',
    en: 'An amount is still to be paid.',
    zh: '仍有金额未付。',
  },
  err_unpaid_nothing_due: {
    fr: 'Rien à payer : encaissez la vente normalement.',
    en: 'Nothing to pay: take the sale normally.',
    zh: '无需付款：请正常结账。',
  },
  err_refund_unpaid_sale: {
    fr: "Cette vente n'a pas été payée : rien à rembourser.",
    en: 'This sale was not paid: nothing to refund.',
    zh: '此笔销售未付款：无可退款。',
  },
  err_refund_already_done: {
    fr: 'Cette vente est déjà remboursée en totalité.',
    en: 'This sale has already been refunded in full.',
    zh: '此笔销售已全额退款。',
  },
  err_takeaway_not_registered: {
    fr: 'Une vente à emporter se termine par un paiement.',
    en: 'A takeaway ends with a payment.',
    zh: '外带订单须以付款结束。',
  },
  err_order_total_negative: {
    fr: 'Le total ne peut pas être négatif.',
    en: 'The total cannot be negative.',
    zh: '总额不能为负数。',
  },
  err_amount_zero: {
    fr: 'Saisissez un montant supérieur à zéro.',
    en: 'Enter an amount above zero.',
    zh: '请输入大于零的金额。',
  },
  err_money_reason_invalid: {
    fr: 'Choisissez le motif du mouvement (100 caractères au plus).',
    en: 'Choose the reason for the movement (100 characters at most).',
    zh: '请选择款项变动原因（最多100个字符）。',
  },
  err_amount_negative: {
    fr: 'Le montant ne peut pas être négatif.',
    en: 'The amount cannot be negative.',
    zh: '金额不能为负数。',
  },
  err_z_report_empty: {
    fr: "Rien à clôturer : aucune opération n'a été enregistrée depuis le dernier rapport Z.",
    en: 'Nothing to close: no operation was recorded since the last Z report.',
    zh: '无需结账：自上次Z报表以来没有任何记录。',
  },
  err_previous_day_open: {
    fr: "La journée précédente n'est pas clôturée : son rapport Z automatique est en cours. Réessayez dans une minute.",
    en: 'The previous day is not closed: its automatic Z report is under way. Try again in a minute.',
    zh: '前一天尚未结账：正在自动生成Z报表。请一分钟后重试。',
  },
  err_order_already_closed: {
    fr: 'Cette commande est déjà payée.',
    en: 'This order is already paid.',
    zh: '该订单已付款。',
  },
  err_event_not_found: { fr: 'Ticket introuvable.', en: 'Ticket not found.', zh: '未找到票据。' },
  err_original_incomplete: {
    fr: "Le ticket d'origine est incomplet ({field}). Contactez votre technicien.",
    en: 'The original ticket is incomplete ({field}). Contact your technician.',
    zh: '原始票据不完整（{field}），请联系技术人员。',
  },
  err_event_label_unknown: {
    fr: 'Type de ticket inconnu ({label}).',
    en: 'Unknown ticket type ({label}).',
    zh: '未知票据类型（{label}）。',
  },
  err_nothing_to_refund: {
    fr: 'Choisissez au moins un article à rembourser.',
    en: 'Choose at least one item to refund.',
    zh: '请至少选择一件退款商品。',
  },
  err_not_refundable: {
    fr: 'Seul un ticket de vente se rembourse (ici : {label}).',
    en: 'Only a sale ticket can be refunded (here: {label}).',
    zh: '只能对销售票据退款（此处：{label}）。',
  },
  err_refund_quantity_positive: {
    fr: 'Quantité à rembourser invalide (produit {product}).',
    en: 'Invalid refund quantity (product {product}).',
    zh: '退款数量无效（商品{product}）。',
  },
  err_refund_product_not_sold: {
    fr: "Le produit {product} n'est pas sur le ticket d'origine.",
    en: 'Product {product} is not on the original ticket.',
    zh: '商品{product}不在原始票据上。',
  },
  err_refund_exceeds_sold: {
    fr: 'Produit {product} : {requested} demandé(s), {sold} vendu(s), {refunded} déjà remboursé(s).',
    en: 'Product {product}: {requested} requested, {sold} sold, {refunded} already refunded.',
    zh: '商品{product}：申请{requested}，已售{sold}，已退{refunded}。',
  },
  err_print_original_unsupported: {
    fr: "Seul le ticket d'une vente ou d'une copie peut être imprimé ici.",
    en: "Only a sale's or a copy's ticket can be printed here.",
    zh: '此处只能打印销售或副本的票据。',
  },
  err_copy_nothing_to_print: {
    fr: "Cet événement n'a ni ticket ni rapport à réimprimer.",
    en: 'This event has no ticket or report to print again.',
    zh: '该事件没有可重印的票据或报表。',
  },
  err_refund_line_ambiguous: {
    fr: 'Le produit {product} a été vendu à plusieurs prix : choisissez la ligne à rembourser.',
    en: 'Product {product} was sold at several prices: pick the line to refund.',
    zh: '商品{product}以多个价格售出：请选择要退款的行。',
  },
  err_refund_in_training: {
    fr: 'Une vente réelle ne se rembourse pas en mode formation.',
    en: 'A real sale cannot be refunded in training mode.',
    zh: '培训模式下不能退款真实销售。',
  },
  err_refund_of_refund: {
    fr: 'Un remboursement ne se rembourse pas.',
    en: 'A refund cannot be refunded.',
    zh: '退款不能再退款。',
  },
  err_open_orders_training: {
    fr: 'Encaissez ou videz les commandes ouvertes avant de changer de mode',
    en: 'Pay or empty the open orders before switching mode',
    zh: '切换模式前请结清或清空未结订单',
  },
  err_order_other_mode: {
    fr: "Cette commande a été ouverte dans l'autre mode (formation ou réel). Changez de mode pour l'encaisser ou la vider.",
    en: 'This order was opened in the other mode (training or real). Switch mode to pay or empty it.',
    zh: '此订单是在另一模式（培训或正式）下开立的。请切换模式后再结账或清空。',
  },
  err_eft_not_configured: {
    fr: "Aucun terminal de paiement n'est relié à cette caisse.",
    en: 'No payment terminal is linked to this till.',
    zh: '此收银机未连接支付终端。',
  },
  err_eft_training: {
    fr: "Mode formation : aucune carte réelle n'est débitée. Encodez le paiement par carte à la main.",
    en: 'Training mode: no real card is charged. Enter the card payment by hand.',
    zh: '培训模式：不会从真实银行卡扣款。请手动登记刷卡付款。',
  },
  err_eft_amount_invalid: {
    fr: "Montant invalide : il doit être positif et ne pas dépasser ce qu'il reste à payer.",
    en: 'Invalid amount: it must be positive and not more than what is left to pay.',
    zh: '金额无效：必须为正数，且不得超过剩余应付金额。',
  },
  err_eft_pending: {
    fr: "Un paiement par carte attend encore sa réponse : vérifiez-le d'abord. Rien d'autre n'est encaissé ni enregistré.",
    en: 'A card payment is still waiting for its answer: check it first. Nothing else is charged or recorded.',
    zh: '有一笔刷卡付款仍在等待结果：请先查询。在此之前不会收取或登记其他款项。',
  },
  err_eft_busy: {
    fr: "Le terminal de paiement est occupé avec un autre paiement. Rien n'a été débité.",
    en: 'The payment terminal is busy with another payment. Nothing was charged.',
    zh: '支付终端正忙于另一笔付款。未扣款。',
  },
  err_eft_unreachable: {
    fr: "Le terminal de paiement est injoignable. Rien n'a été débité. ({detail})",
    en: 'The payment terminal cannot be reached. Nothing was charged. ({detail})',
    zh: '无法连接支付终端。未扣款。（{detail}）',
  },
  err_eft_rejected: {
    fr: "Le terminal de paiement a refusé la demande. Rien n'a été débité. ({detail})",
    en: 'The payment terminal refused the request. Nothing was charged. ({detail})',
    zh: '支付终端拒绝了请求。未扣款。（{detail}）',
  },
  err_eft_payment_not_usable: {
    fr: 'Ce paiement par carte ne peut pas être utilisé ici : utilisez chaque paiement approuvé de cette commande, pour son montant exact.',
    en: 'This card payment cannot be used here: use every approved payment of this order, for its exact amount.',
    zh: '此刷卡付款无法在此使用：请按准确金额使用本订单的每一笔已批准付款。',
  },
  err_eft_below_charged: {
    fr: 'La carte du client a déjà été débitée de {amount} € : la commande ne peut pas descendre sous ce montant.',
    en: "The customer's card has already been charged {amount} €: the order cannot go below that amount.",
    zh: '客户的银行卡已被扣款 {amount} €：订单金额不能低于此数。',
  },
  err_eft_edit_pending: {
    fr: "Un paiement par carte attend encore sa réponse : vérifiez-le d'abord. La commande ne peut pas être modifiée entre-temps.",
    en: 'A card payment is still waiting for its answer: check it first. The order cannot be changed meanwhile.',
    zh: '有一笔刷卡付款仍在等待结果：请先查询。在此之前不能修改订单。',
  },
  err_eft_resolution_invalid: {
    fr: "Indiquez la raison et, pour un paiement approuvé, la référence du terminal (200 caractères au plus). Rien n'a été modifié.",
    en: "Give the reason and, for an approved payment, the terminal's reference (at most 200 characters). Nothing was changed.",
    zh: '请填写原因；若为已批准付款，还需填写终端参考号（最多 200 个字符）。未做任何更改。',
  },
  err_digital_unavailable: {
    fr: "Le ticket par e-mail n'est pas configuré sur cette caisse.",
    en: 'Email tickets are not set up on this terminal.',
    zh: '此收银机未配置电子邮件票据。',
  },
  err_email_invalid: {
    fr: 'Adresse e-mail invalide.',
    en: 'Invalid email address.',
    zh: '电子邮件地址无效。',
  },
  err_already_printed: {
    fr: 'Le ticket original est déjà imprimé : imprimez une copie.',
    en: 'The original ticket is already printed: print a copy.',
    zh: '原始票据已打印：请打印副本。',
  },
  err_email_sent: {
    fr: 'Le ticket a été envoyé par e-mail : imprimez une copie.',
    en: 'The ticket was sent by email: print a copy.',
    zh: '票据已通过电子邮件发送：请打印副本。',
  },
  err_printer_not_configured: {
    fr: 'Aucune imprimante configurée.',
    en: 'No printer configured.',
    zh: '未配置打印机。',
  },
  err_print_failed: {
    fr: "L'impression a échoué. Vérifiez l'imprimante. ({detail})",
    en: 'Printing failed. Check the printer. ({detail})',
    zh: '打印失败，请检查打印机。（{detail}）',
  },
  err_support_unavailable: {
    fr: "L'assistance à distance n'est pas installée sur cette caisse.",
    en: 'Remote support is not installed on this terminal.',
    zh: '此收银机未安装远程协助。',
  },
  err_support_running: {
    fr: "Une session d'assistance est déjà en cours.",
    en: 'A support session is already running.',
    zh: '远程协助会话已在进行中。',
  },
  err_support_start_failed: {
    fr: "L'assistance à distance n'a pas démarré. ({detail})",
    en: 'Remote support did not start. ({detail})',
    zh: '远程协助未能启动。（{detail}）',
  },
  err_signing_busy: {
    fr: 'La caisse enregistre une autre opération : réessayez dans un instant.',
    en: 'The till is recording another operation: try again in a moment.',
    zh: '收银机正在登记另一操作：请稍后重试。',
  },
  err_order_sign_pending: {
    fr: "Cette commande attend la réponse du FDM : elle ne peut pas changer pour l'instant.",
    en: "This order waits for the FDM's answer: it cannot change for now.",
    zh: '此订单正在等待FDM的回应：暂时不能修改。',
  },
  err_period_closed: {
    fr: "La journée de cet enregistrement est déjà clôturée : rien n'a été enregistré.",
    en: 'The day of this record is already closed: nothing was recorded.',
    zh: '此记录所属的营业日已结账：未登记任何内容。',
  },
  err_concurrent_operation: {
    fr: "Une autre opération était en cours : rien n'a été enregistré, réessayez.",
    en: 'Another operation was in progress: nothing was recorded, try again.',
    zh: '另一操作正在进行：未记录任何内容，请重试。',
  },
  err_config_tables: {
    fr: 'Plan de salle invalide : indiquez des numéros et des plages, par exemple « 1-12, 20-25 ». Détail : {detail}',
    en: 'Invalid table plan: numbers and ranges such as "1-12, 20-25" expected. Detail: {detail}',
    zh: '桌位设置无效：请填写编号和范围，例如“1-12, 20-25”。 详情：{detail}',
  },
  err_config_pos_id: {
    fr: 'Identifiant de la caisse (pos_id) invalide : 14 majuscules ou chiffres. Détail : {detail}',
    en: 'Invalid till identifier (pos_id): 14 upper-case letters or digits. Detail: {detail}',
    zh: '收银机标识（pos_id）无效：需要14位大写字母或数字。 详情：{detail}',
  },
  err_config_restaurant_vat: {
    fr: 'Numéro de TVA du restaurant invalide : BE suivi de 10 chiffres (par exemple BE0499999960). Détail : {detail}',
    en: 'Invalid restaurant VAT number: BE followed by 10 digits (for example BE0499999960). Detail: {detail}',
    zh: '餐厅增值税号无效：BE 后跟10位数字（例如 BE0499999960）。 详情：{detail}',
  },
  err_config_restaurant_est_no: {
    fr: "Numéro d'unité d'établissement invalide : 10 chiffres. Détail : {detail}",
    en: 'Invalid establishment unit number: 10 digits. Detail: {detail}',
    zh: '营业单位编号无效：需要10位数字。 详情：{detail}',
  },
  err_config_identity: {
    fr: "Identifiant du terminal ou de l'appareil invalide. Détail : {detail}",
    en: 'Invalid terminal or device identifier. Detail: {detail}',
    zh: '终端或设备标识无效。 详情：{detail}',
  },
  err_config_ticket_header: {
    fr: "Le nom ou l'adresse du restaurant, imprimés sur chaque ticket, ne peuvent pas être vides. Détail : {detail}",
    en: 'The restaurant name or address, printed on every ticket, must not be empty. Detail: {detail}',
    zh: '每张小票上打印的餐厅名称或地址不能为空。 详情：{detail}',
  },
  err_config_fdm_url: {
    fr: 'Adresse du FDM (fdm_url) invalide : une adresse http ou https est attendue. Détail : {detail}',
    en: 'Invalid FDM address (fdm_url): an http or https address is expected. Detail: {detail}',
    zh: 'FDM地址（fdm_url）无效：需要 http 或 https 地址。 详情：{detail}',
  },
  err_config_fdm_files: {
    fr: 'Fichiers du FDM (jeton, certificats) manquants ou inutilisables. Détail : {detail}',
    en: 'FDM files (token, certificates) missing or unusable. Detail: {detail}',
    zh: 'FDM文件（令牌、证书）缺失或无法使用。 详情：{detail}',
  },
  err_config_language: {
    fr: 'Langue de la configuration invalide : fr, nl, de, en ou zh. Détail : {detail}',
    en: 'Invalid language setting: fr, nl, de, en or zh. Detail: {detail}',
    zh: '语言设置无效：fr、nl、de、en 或 zh。 详情：{detail}',
  },
  err_config_day_end_hour: {
    fr: 'Heure de fin de journée invalide : de 0 à 12. Détail : {detail}',
    en: 'Invalid end-of-day hour: 0 to 12. Detail: {detail}',
    zh: '日结时间无效：0到12。 详情：{detail}',
  },
  err_config_missing: {
    fr: "Aucune configuration : l'identité de développement n'est pas acceptable sur une caisse installée. Détail : {detail}",
    en: 'No configuration: the development identity is not acceptable on an installed till. Detail: {detail}',
    zh: '没有配置：已安装的收银机不能使用开发身份。 详情：{detail}',
  },
  err_config_pili_api: {
    fr: 'Réglage pili-api invalide (adresse ou fichier du jeton). Détail : {detail}',
    en: 'Invalid pili-api setting (address or token file). Detail: {detail}',
    zh: 'pili-api 设置无效（地址或令牌文件）。 详情：{detail}',
  },
  err_config_digital_ticket: {
    fr: 'Réglage du ticket par email invalide. Détail : {detail}',
    en: 'Invalid e-mail ticket setting. Detail: {detail}',
    zh: '电子邮件小票设置无效。 详情：{detail}',
  },
  err_config_export: {
    fr: "Réglage de l'export nocturne invalide. Détail : {detail}",
    en: 'Invalid nightly export setting. Detail: {detail}',
    zh: '夜间导出设置无效。 详情：{detail}',
  },
  err_config_scale: {
    fr: 'Réglage de la balance invalide. Détail : {detail}',
    en: 'Invalid scale setting. Detail: {detail}',
    zh: '电子秤设置无效。 详情：{detail}',
  },
  err_config_payment_terminal: {
    fr: 'Réglage du terminal de paiement invalide. Détail : {detail}',
    en: 'Invalid payment terminal setting. Detail: {detail}',
    zh: '支付终端设置无效。 详情：{detail}',
  },
  err_config_peppol: {
    fr: 'Réglage Peppol invalide. Détail : {detail}',
    en: 'Invalid Peppol setting. Detail: {detail}',
    zh: 'Peppol 设置无效。 详情：{detail}',
  },
  err_invoice_no_sales: {
    fr: 'Choisissez au moins une vente à facturer.',
    en: 'Choose at least one sale to invoice.',
    zh: '请至少选择一笔要开发票的销售。',
  },
  err_invoice_sale_not_found: {
    fr: 'La vente {event} est introuvable.',
    en: 'Sale {event} was not found.',
    zh: '找不到销售 {event}。',
  },
  err_invoice_not_a_sale: {
    fr: "L'événement {event} n'est pas une vente normale : seules les ventes sont facturables.",
    en: 'Event {event} is not a normal sale: only sales can be invoiced.',
    zh: '事件 {event} 不是普通销售：只有销售可以开发票。',
  },
  err_invoice_gift_voucher_sale: {
    fr: 'Le ticket {event} vend un bon cadeau : un bon cadeau est hors du champ de la TVA et ne peut pas figurer sur une facture.',
    en: 'Ticket {event} sells a gift voucher: a gift voucher is outside the scope of VAT and cannot be invoiced.',
    zh: '票据 {event} 售出了礼品券：礼品券不属于增值税范围，不能开发票。',
  },
  err_invoice_sale_already_invoiced: {
    fr: 'La vente {event} figure déjà sur la facture {invoice}.',
    en: 'Sale {event} is already on invoice {invoice}.',
    zh: '销售 {event} 已在发票 {invoice} 上。',
  },
  err_invoice_training_mode: {
    fr: 'Pas de facture en mode formation.',
    en: 'No invoices in training mode.',
    zh: '培训模式下不能开发票。',
  },
  err_invoice_peppol_required: {
    fr: "Ce client a un numéro de TVA belge : la facture doit passer par Peppol, qui n'est pas configuré sur cette installation. Contactez le support.",
    en: 'This customer has a Belgian VAT number: the invoice must go through Peppol, which is not set up on this installation. Contact support.',
    zh: '该客户有比利时增值税号：发票必须通过 Peppol 发送，但此安装未配置 Peppol。请联系支持。',
  },
  err_customer_vat_invalid: {
    fr: 'Numéro de TVA invalide. Vérifiez les chiffres.',
    en: 'Invalid VAT number. Check the digits.',
    zh: '增值税号无效。请检查数字。',
  },
  err_customer_incomplete: {
    fr: 'Information client manquante : {field}.',
    en: 'Customer information missing: {field}.',
    zh: '缺少客户信息：{field}。',
  },
  err_customer_not_found: {
    fr: 'Client introuvable.',
    en: 'Customer not found.',
    zh: '找不到客户。',
  },
  err_peppol_not_configured: {
    fr: "Peppol n'est pas configuré sur cette installation.",
    en: 'Peppol is not set up on this installation.',
    zh: '此安装未配置 Peppol。',
  },
  err_peppol_delivery_not_found: {
    fr: 'Envoi Peppol introuvable.',
    en: 'Peppol delivery not found.',
    zh: '找不到 Peppol 发送记录。',
  },
  err_peppol_delivery_not_parked: {
    fr: 'Seul un envoi en échec peut être relancé.',
    en: 'Only a failed delivery can be retried.',
    zh: '只有失败的发送才能重试。',
  },
  err_config_alerts: {
    fr: 'Réglage des alertes propriétaire invalide (fichier du jeton ou adresse). Détail : {detail}',
    en: 'Invalid owner alerts setting (token file or address). Detail: {detail}',
    zh: '店主警报设置无效（令牌文件或地址）。 详情：{detail}',
  },
  err_config_other: {
    fr: 'Configuration invalide ou illisible. Détail : {detail}',
    en: 'Invalid or unreadable configuration. Detail: {detail}',
    zh: '配置无效或无法读取。 详情：{detail}',
  },
  err_internal_error: {
    fr: 'Erreur interne. Contactez votre technicien. ({detail})',
    en: 'Internal error. Contact your technician. ({detail})',
    zh: '内部错误，请联系技术人员。（{detail}）',
  },
  pin_choose: { fr: 'Choisissez votre PIN', en: 'Choose your PIN', zh: '设置您的PIN' },
  pin_chosen: { fr: 'PIN enregistré', en: 'PIN saved', zh: 'PIN已保存' },
  pin_first_login_hint: {
    fr: "Première connexion d'un gérant : choisissez un PIN à 4 chiffres. Il sera demandé à chaque connexion.",
    en: 'First login of a manager: choose a 4-digit PIN. It will be asked at every login.',
    zh: '经理首次登录：请设置4位PIN，以后每次登录都需要输入。',
  },
  pin_confirm: { fr: 'Confirmer le PIN', en: 'Confirm PIN', zh: '确认PIN' },
  pin_mismatch: { fr: 'Les PIN ne correspondent pas', en: "PINs don't match", zh: 'PIN不匹配' },
  other_insz: { fr: 'Autre (INSZ)', en: 'Other (INSZ)', zh: '其他 (INSZ)' },
  digits_required: { fr: '11 chiffres requis', en: '11 digits required', zh: '需要11位数字' },

  // Tables
  free: { fr: 'Libre', en: 'Free', zh: '空桌' },
  items_short: { fr: 'art.', en: 'items', zh: '件' },
  takeaway_new: { fr: 'À emporter', en: 'Takeaway', zh: '外带' },
  takeaway_badge: { fr: 'À emporter', en: 'Takeaway', zh: '外带' },
  // Numbered takeaway (UX audit T2): the customer name and phone, local data.
  takeaway_add_name: { fr: 'Ajouter un nom', en: 'Add a name', zh: '添加姓名' },
  takeaway_edit_customer: { fr: 'Modifier le client', en: 'Edit customer', zh: '修改顾客' },
  takeaway_name_title: { fr: 'Nom du client', en: 'Customer name', zh: '顾客姓名' },
  takeaway_name_placeholder: { fr: 'Nom (facultatif)', en: 'Name (optional)', zh: '姓名（可选）' },
  takeaway_name_hint: {
    fr: 'Imprimé sur le bon de cuisine. Effacé après 72 heures.',
    en: 'Printed on the kitchen slip. Erased after 72 hours.',
    zh: '打印在厨房单上，72小时后删除。',
  },
  takeaway_phone_title: {
    fr: 'Téléphone du client (facultatif)',
    en: 'Customer phone (optional)',
    zh: '顾客电话（可选）',
  },
  // The takeaway the customer pays when collecting it, sent to the kitchen before.
  pickup_button: { fr: 'Payer au retrait', en: 'Pay on collection', zh: '取餐时付款' },
  pickup_title: {
    fr: 'À emporter, payer au retrait',
    en: 'Takeaway, pay on collection',
    zh: '外带，取餐时付款',
  },
  pickup_time_hint: {
    fr: 'Heure du retrait (facultatif). La commande part en cuisine.',
    en: 'Collection time (optional). The order goes to the kitchen.',
    zh: '取餐时间（可选）。订单将送往厨房。',
  },
  pickup_no_time: { fr: 'Sans heure', en: 'No time', zh: '不填时间' },
  pickup_at: { fr: 'Retrait {time}', en: 'Collection {time}', zh: '{time} 取餐' },
  pickup_add_time: { fr: 'Heure du retrait', en: 'Collection time', zh: '取餐时间' },
  pickup_list: { fr: 'À retirer', en: 'To collect', zh: '待取餐' },
  pickup_close_cancelled: {
    fr: 'Clôturer la commande annulée',
    en: 'Close the cancelled order',
    zh: '关闭已取消的订单',
  },
  pickup_closed: {
    fr: 'Commande annulée clôturée',
    en: 'Cancelled order closed',
    zh: '已取消的订单已关闭',
  },
  err_takeaway_pickup_disabled: {
    fr: "« Payer au retrait » n'est pas activé sur cette caisse.",
    en: '"Pay on collection" is not switched on for this till.',
    zh: '本收银机未启用“取餐时付款”。',
  },
  err_takeaway_pickup_time_invalid: {
    fr: 'Heure impossible : de 00:00 à 23:59.',
    en: 'Time not accepted: from 00:00 to 23:59.',
    zh: '时间无效：请输入00:00到23:59。',
  },
  err_takeaway_pickup_registered: {
    fr: 'Cette commande est déjà partie en cuisine : elle reste à payer au retrait.',
    en: 'This order already went to the kitchen: it stays paid on collection.',
    zh: '该订单已送厨房，仍为取餐时付款。',
  },
  takeaway_phone_none: { fr: 'Pas de numéro', en: 'No number', zh: '无号码' },
  takeaway_phone_skip: { fr: 'Passer', en: 'Skip', zh: '跳过' },
  err_takeaway_number_invalid: {
    fr: 'Le premier numéro à emporter va de {min} à {max}.',
    en: 'The first takeaway number goes from {min} to {max}.',
    zh: '外带起始号码为{min}到{max}。',
  },
  err_covers_invalid: {
    fr: 'Nombre de couverts impossible : un nombre de 1 à {max}.',
    en: 'Covers not accepted: a number from 1 to {max}.',
    zh: '人数无效：请输入1到{max}之间的数字。',
  },
  err_takeaway_name_invalid: {
    fr: "Nom impossible : {max} caractères au plus, lettres, chiffres et accents que l'imprimante sait imprimer.",
    en: 'Name not accepted: {max} characters at most, letters, digits and accents the printer can print.',
    zh: '姓名无效：最多{max}个字符，仅限打印机可打印的字母、数字和重音符号。',
  },
  err_takeaway_phone_invalid: {
    fr: 'Téléphone impossible : des chiffres seulement (3 à 15), {max} caractères au plus.',
    en: 'Phone not accepted: digits only (3 to 15), {max} characters at most.',
    zh: '电话无效：仅限数字（3至15位），最多{max}个字符。',
  },
  err_takeaway_customer_not_takeaway: {
    fr: 'Un nom et un téléphone se mettent sur un À emporter de la caisse (ni une table, ni une commande en ligne).',
    en: 'A name and phone go on a till takeaway (not a table, not an online order).',
    zh: '姓名和电话只能填在收银台的外带订单上（不是桌位，也不是线上订单）。',
  },

  // Reports
  report_x: { fr: 'Rapport X', en: 'X Report', zh: 'X报表' },
  report_z: { fr: 'Rapport Z', en: 'Z Report', zh: 'Z报表' },
  report_x_desc: { fr: 'Résumé en cours de journée', en: 'Mid-day summary', zh: '日中汇总' },
  report_user_x: { fr: 'Rapport utilisateurs X', en: 'User X Report', zh: '员工X报表' },
  report_user_x_desc: {
    fr: 'Ventes et pointages par employé',
    en: 'Per-employee sales & presence',
    zh: '按员工统计销售和打卡',
  },
  confirm_z: { fr: 'Confirmer la clôture ?', en: 'Confirm the day close?', zh: '确认日结？' },
  report_z_desc: {
    fr: 'Fin de journée (remise à zéro)',
    en: 'End of day (reset)',
    zh: '日结（清零）',
  },
  generate: { fr: 'Générer', en: 'Generate', zh: '生成' },
  report_generated: { fr: 'Rapport généré', en: 'Report generated', zh: '报表已生成' },
  report_history_title: { fr: 'Historique Z', en: 'Z History', zh: 'Z报表记录' },
  report_reprint: { fr: 'Réimprimer', en: 'Reprint', zh: '重印' },
  report_reprint_users: {
    fr: 'Réimprimer (utilisateurs)',
    en: 'Reprint (users)',
    zh: '重印（用户）',
  },
  report_reprint_ok: { fr: 'Copie envoyée', en: 'Copy sent', zh: '已发送副本' },
  report_no_history: { fr: 'Aucun rapport Z', en: 'No Z reports', zh: '暂无Z报表' },
  z_report_warning: {
    fr: "Rapport Z non effectué aujourd'hui",
    en: 'Z-report not done today',
    zh: '今日未生成Z报表',
  },
  printer_paper_out: { fr: 'Papier épuisé', en: 'Paper out', zh: '缺纸' },
  printer_cover_open: { fr: 'Capot ouvert', en: 'Cover open', zh: '盖板打开' },
  printer_check: { fr: "Vérifiez l'imprimante", en: 'Check printer', zh: '检查打印机' },

  // Header status indicators (§8.1) - functional labels, not technical
  status_register: { fr: 'Caisse', en: 'Register', zh: '收银' },
  status_printer: { fr: 'Ticket', en: 'Printer', zh: '打印' },

  // Settings
  settings: { fr: 'Paramètres', en: 'Settings', zh: '设置' },
  training_mode: { fr: 'Mode Formation', en: 'Training Mode', zh: '培训模式' },
  training_desc: {
    fr: 'Événements marqués T (non fiscaux)',
    en: 'Events marked T (non-fiscal)',
    zh: '标记为T的事件（非财务）',
  },
  active: { fr: 'ACTIF', en: 'ACTIVE', zh: '已开启' },
  inactive: { fr: 'INACTIF', en: 'INACTIVE', zh: '未开启' },
  language: {
    fr: 'Langue de la page d’accueil',
    en: 'Home page language',
    zh: '首页语言',
  },
  language_desc: {
    fr: 'Noms des produits et catégories',
    en: 'Product and category names',
    zh: '产品和分类名称',
  },
  employees: { fr: 'Employés', en: 'Employees', zh: '员工' },
  add: { fr: 'Ajouter', en: 'Add', zh: '添加' },
  name: { fr: 'Nom', en: 'Name', zh: '姓名' },
  role: { fr: 'Rôle', en: 'Role', zh: '角色' },
  config_problems: {
    fr: "Configuration invalide : le FDM refusera les tickets. Appelez l'installateur.",
    en: 'Invalid configuration: the FDM will refuse tickets. Call the installer.',
    zh: '配置无效：FDM 将拒绝票据。请联系安装人员。',
  },
  deactivate: { fr: 'Désactiver', en: 'Deactivate', zh: '停用' },
  confirm_deactivate: { fr: 'Confirmer ?', en: 'Confirm?', zh: '确认？' },
  role_admin: { fr: 'Gérant', en: 'Manager', zh: '经理' },
  role_cashier: { fr: 'Serveur', en: 'Server', zh: '服务员' },
  role_waiter: { fr: 'Apprenti', en: 'Apprentice', zh: '学徒' },
  role_presence: { fr: 'Présence seule', en: 'Presence only', zh: '仅考勤' },
  info: { fr: 'Informations', en: 'Information', zh: '信息' },
  printer_none: { fr: 'Non configurée', en: 'Not configured', zh: '未配置' },

  // SettingsView - worker management + info rows
  settings_name_placeholder: { fr: 'Nom', en: 'Name', zh: '姓名' },
  settings_insz_placeholder: {
    fr: 'INSZ (11 chiffres)',
    en: 'INSZ (11 digits)',
    zh: 'INSZ (11位)',
  },
  settings_err_name_insz_required: {
    fr: 'Nom et INSZ requis',
    en: 'Name and INSZ required',
    zh: '姓名和INSZ必填',
  },
  settings_err_11_digits_required: {
    fr: '11 chiffres requis',
    en: '11 digits required',
    zh: '必须为11位',
  },
  settings_pos_id_label: { fr: 'POS ID', en: 'POS ID', zh: 'POS ID' },
  settings_terminal_label: { fr: 'Terminal', en: 'Terminal', zh: '终端' },
  settings_restaurant_label: { fr: 'Restaurant', en: 'Restaurant', zh: '餐厅' },
  settings_fdm_label: { fr: 'FDM', en: 'FDM', zh: 'FDM' },
  settings_printer_label: { fr: 'Imprimante', en: 'Printer', zh: '打印机' },

  // Refund
  copy_ticket: { fr: 'Copie de ticket', en: 'Ticket copy', zh: '票据副本' },
  copy_select_ticket: { fr: 'Ticket à copier', en: 'Ticket to copy', zh: '选择要复制的票据' },
  copy_none: { fr: 'Aucun ticket récent', en: 'No recent ticket', zh: '没有最近的票据' },
  copy_kind_sale: { fr: 'Vente', en: 'Sale', zh: '销售' },
  copy_kind_refund: { fr: 'Remboursement', en: 'Refund', zh: '退款' },
  copy_kind_pre_bill: { fr: 'Addition', en: 'Bill', zh: '账单' },
  copy_kind_training: { fr: 'Formation', en: 'Training', zh: '培训' },
  refund: { fr: 'Remboursement', en: 'Refund', zh: '退款' },
  refund_select_ticket: { fr: 'Sélectionner le ticket', en: 'Select ticket', zh: '选择票据' },
  refund_select_items: { fr: 'Articles à rembourser', en: 'Items to refund', zh: '退款商品' },
  refund_confirm: { fr: 'Rembourser', en: 'Refund', zh: '退款' },
  // The one confirmation before the refund is signed (the row action stays "Rembourser").
  refund_confirm_final: {
    fr: 'Confirmer le remboursement',
    en: 'Confirm the refund',
    zh: '确认退款',
  },
  refund_cash_total: {
    fr: 'À rembourser en espèces',
    en: 'To pay back in cash',
    zh: '现金退还金额',
  },
  refund_success: { fr: 'Remboursement enregistré', en: 'Refund recorded', zh: '退款已记录' },
  refund_none: { fr: 'Aucun ticket récent', en: 'No recent tickets', zh: '无近期票据' },

  // Cash management (Event F)
  cash_section: { fr: 'Gestion caisse', en: 'Cash management', zh: '现金管理' },
  cash_in: { fr: 'Entrée de caisse', en: 'Cash in', zh: '现金入账' },
  cash_out: { fr: 'Sortie de caisse', en: 'Cash out', zh: '现金出账' },
  cash_open_drawer: { fr: 'Ouvrir tiroir', en: 'Open drawer', zh: '打开钱箱' },
  cash_declaration: {
    fr: 'Déclarer le contenu du tiroir',
    en: 'Declare the drawer count',
    zh: '申报钱箱现金',
  },
  cash_declaration_hint: {
    fr: 'Montant compté dans le tiroir',
    en: 'Amount counted in the drawer',
    zh: '钱箱中清点的金额',
  },
  kitchen_slip_failed: {
    fr: 'Bon de commande non imprimé : touchez le voyant Cuisine pour le réimprimer.',
    en: 'Order slip not printed: tap the Kitchen light to print it again.',
    zh: '点单小票未打印：点击“厨房”指示灯重新打印。',
  },
  failed_slips_title: { fr: 'Bons non imprimés', en: 'Slips not printed', zh: '未打印的小票' },
  failed_slip_direct: { fr: 'Vente directe', en: 'Direct sale', zh: '直接销售' },
  failed_slip_reprint: { fr: 'Réimprimer', en: 'Print again', zh: '重新打印' },
  failed_slip_dismiss: { fr: 'Retirer', en: 'Remove', zh: '移除' },
  failed_slip_printed: { fr: 'Bon réimprimé.', en: 'Slip printed.', zh: '小票已打印。' },
  failed_slip_again: {
    fr: "L'imprimante ne répond toujours pas.",
    en: 'The printer still does not answer.',
    zh: '打印机仍无响应。',
  },
  status_reason_slips_waiting: {
    fr: "Des bons ne sont pas sortis. Réimprimez-les quand l'imprimante fonctionne.",
    en: 'Some slips did not print. Print them again once the printer works.',
    zh: '有小票未打印。打印机恢复后请重新打印。',
  },
  status_reason_printers_down: {
    fr: 'Ne répond pas : {names}. Vérifiez le papier, le capot et le réseau.',
    en: 'Not answering: {names}. Check the paper, the cover and the network.',
    zh: '无响应：{names}。请检查纸张、机盖和网络。',
  },
  cash_declared: {
    fr: 'Contenu du tiroir déclaré',
    en: 'Drawer count declared',
    zh: '钱箱现金已申报',
  },
  cash_amount_placeholder: { fr: 'Montant (€)', en: 'Amount (€)', zh: '金额 (€)' },
  cash_reason_placeholder: { fr: 'Motif', en: 'Reason', zh: '原因' },
  cash_success_drawer: {
    fr: 'Mouvement enregistré · tiroir ouvert',
    en: 'Movement recorded · drawer open',
    zh: '已记录 · 钱箱已打开',
  },
  cash_failed: { fr: 'Mouvement non enregistré', en: 'Movement not recorded', zh: '未记录' },
  cash_already_recorded: {
    fr: 'Déjà enregistré après la réponse tardive du FDM : rien n’a été signé une deuxième fois.',
    en: 'Already recorded after the FDM’s late answer: nothing was signed a second time.',
    zh: 'FDM 延迟回复后已登记，没有重复签名。',
  },
  cash_drawer_opened: { fr: 'Tiroir ouvert', en: 'Drawer opened', zh: '钱箱已打开' },
  cash_err_amount: { fr: 'Montant invalide', en: 'Invalid amount', zh: '金额无效' },

  // Training banner
  training_banner: {
    fr: 'MODE FORMATION · Les ventes ne comptent pas dans le chiffre d’affaires',
    en: 'TRAINING MODE · Sales do not count in the turnover',
    zh: '培训模式 · 销售不计入营业额',
  },

  // Ticket delivery - medium picker (checkout / refund / copy)
  delivery_paper: { fr: 'Papier', en: 'Paper', zh: '纸质' },
  delivery_email: { fr: 'E-mail', en: 'Email', zh: '电子邮件' },
  delivery_both: { fr: 'Les deux', en: 'Both', zh: '两者都要' },
  delivery_unreachable_note: {
    fr: "Service e-mail indisponible : le ticket papier sera imprimé, l'e-mail sera envoyé dès que possible.",
    en: 'Email service unavailable: the paper ticket will print now, the email will send later.',
    zh: '邮件服务暂不可用：将立即打印纸质票据，邮件稍后发送。',
  },

  // Ticket delivery - email keypad
  delivery_enter_email_title: {
    fr: 'Adresse e-mail du client',
    en: "Customer's email address",
    zh: '客户电子邮箱',
  },
  delivery_email_placeholder: {
    fr: "Saisir l'adresse…",
    en: 'Enter address…',
    zh: '输入邮箱地址…',
  },
  delivery_invalid_email: { fr: 'Adresse invalide', en: 'Invalid address', zh: '地址无效' },
  delivery_confirm_title: { fr: "Confirmer l'adresse", en: 'Confirm the address', zh: '确认地址' },
  delivery_confirm_btn: { fr: "Confirmer l'adresse", en: 'Confirm the address', zh: '确认地址' },
  delivery_edit: { fr: 'Modifier', en: 'Edit', zh: '修改' },
  delivery_cancel: { fr: 'Annuler', en: 'Cancel', zh: '取消' },

  // Ticket delivery - outcome (done screen, copy/refund results)
  // The printer did not take the paper, or took it and then stopped.
  paper_not_printed: {
    fr: "Pas imprimé. Vérifiez l'imprimante, puis réimprimez.",
    en: 'Not printed. Check the printer, then reprint.',
    zh: '未打印。请检查打印机后重印。',
  },
  paper_printer_stopped: {
    fr: "Vérifiez l'imprimante ({why}) : l'impression n'est peut-être pas complète.",
    en: 'Check the printer ({why}): the print may be incomplete.',
    zh: '请检查打印机（{why}）：打印可能不完整。',
  },
  paper_printer_error: { fr: 'erreur', en: 'error', zh: '故障' },
  delivery_outcome_printed: { fr: 'Ticket imprimé', en: 'Ticket printed', zh: '票据已打印' },
  delivery_outcome_sent: {
    fr: 'Ticket envoyé à {hint}',
    en: 'Ticket sent to {hint}',
    zh: '票据已发送至{hint}',
  },
  delivery_outcome_queued: {
    fr: 'E-mail en attente, nouvel essai automatique',
    en: 'Email pending, automatic retry',
    zh: '邮件待发送，将自动重试',
  },
  delivery_print_missing: { fr: 'Imprimer le ticket', en: 'Print ticket', zh: '打印票据' },

  // Ticket delivery - Settings "Tickets numériques" panel
  delivery_settings_title: { fr: 'Tickets numériques', en: 'Digital tickets', zh: '电子票据' },
  delivery_settings_refresh: { fr: 'Actualiser', en: 'Refresh', zh: '刷新' },
  delivery_settings_configured: { fr: 'Configuré', en: 'Configured', zh: '已配置' },
  delivery_settings_not_configured: { fr: 'Non configuré', en: 'Not configured', zh: '未配置' },
  delivery_settings_reachable: { fr: 'Joignable', en: 'Reachable', zh: '可连接' },
  delivery_settings_unreachable: { fr: 'Injoignable', en: 'Unreachable', zh: '无法连接' },
  delivery_settings_empty: {
    fr: 'Aucun envoi récent',
    en: 'No recent deliveries',
    zh: '暂无发送记录',
  },
  delivery_attempts: { fr: 'Tentatives', en: 'Attempts', zh: '尝试次数' },
  delivery_last_error: { fr: 'Dernière erreur', en: 'Last error', zh: '最后错误' },
  delivery_status_pending: { fr: 'En attente', en: 'Pending', zh: '待处理' },
  delivery_status_sending: { fr: 'Envoi…', en: 'Sending…', zh: '发送中…' },
  delivery_status_sent: { fr: 'Envoyé', en: 'Sent', zh: '已发送' },
  delivery_status_failed: { fr: 'Échec', en: 'Failed', zh: '失败' },
  delivery_status_fallback_printed: {
    fr: 'Imprimé (secours)',
    en: 'Printed (fallback)',
    zh: '已打印（备用）',
  },
  delivery_status_purged: { fr: 'Purgé', en: 'Purged', zh: '已清除' },

  // Pili header, device lights and FDM alerts
  lock: { fr: 'Verrouiller', en: 'Lock', zh: '锁屏' },
  status_terminal: { fr: 'Paiement', en: 'Payment', zh: '刷卡机' },
  status_scale: { fr: 'Balance', en: 'Scale', zh: '电子秤' },
  scale_busy: { fr: 'pesée en cours', en: 'weighing in progress', zh: '正在称重' },
  scale_check_refused: {
    fr: 'contrôle du logiciel refusé',
    en: 'software check refused',
    zh: '软件校验被拒绝',
  },
  scale_title: { fr: 'Pesée', en: 'Weighing', zh: '称重' },
  scale_stage_waiting: {
    fr: 'Posez le produit sur la balance',
    en: 'Put the product on the scale',
    zh: '请将商品放到秤上',
  },
  scale_stage_stabilizing: {
    fr: 'Stabilisation du poids…',
    en: 'Weight settling…',
    zh: '重量稳定中…',
  },
  scale_stage_checking: {
    fr: 'Contrôle par la balance…',
    en: 'The scale is checking…',
    zh: '秤正在校验…',
  },
  status_kitchen: { fr: 'Cuisine', en: 'Kitchen', zh: '厨房' },
  toast_tap_to_close: { fr: 'Touchez pour fermer', en: 'Tap to close', zh: '点按关闭' },
  // Status light sheet (UX audit L2)
  status_light_aria: { fr: '{name} : {state}', en: '{name}: {state}', zh: '{name}：{state}' },
  status_state_ok: { fr: 'Fonctionne', en: 'Working', zh: '正常' },
  status_state_warn: { fr: 'À surveiller', en: 'Needs attention', zh: '需留意' },
  status_state_err: { fr: 'Ne répond pas', en: 'Not working', zh: '故障' },
  status_state_none: { fr: 'Non configuré', en: 'Not configured', zh: '未配置' },
  status_reason_ok: {
    fr: 'Aucun problème signalé.',
    en: 'No problem reported.',
    zh: '没有发现问题。',
  },
  status_reason_none: {
    fr: "Pas configuré, ou le moteur n'a pas répondu.",
    en: 'Not configured, or the engine did not answer.',
    zh: '未配置，或引擎没有响应。',
  },
  status_reason_fdm_offline: {
    fr: "Le FDM ne répond pas. Vérifiez qu'il est allumé et branché.",
    en: 'The FDM does not answer. Check that it is on and plugged in.',
    zh: 'FDM没有响应。请检查是否已开机并接好线。',
  },
  status_reason_printer_err: {
    fr: "L'imprimante ne répond pas. Vérifiez qu'elle est allumée et sur le réseau.",
    en: 'The printer does not answer. Check that it is on and on the network.',
    zh: '打印机没有响应。请检查是否已开机并连上网络。',
  },
  status_reason_hubrise_err: {
    fr: "Le service des commandes en ligne refuse l'accès, ou des envois sont bloqués. Voyez la Config.",
    en: 'The online orders service refuses access, or some updates are stuck. See Config.',
    zh: '线上订单服务拒绝访问，或有更新被卡住。请查看设置。',
  },
  status_reason_hubrise_warn: {
    fr: "Le service des commandes en ligne ne répond pas, des commandes attendent ou des mises à jour n'ont pas pu partir.",
    en: 'The online orders service does not answer, orders are waiting, or updates could not be sent.',
    zh: '线上订单服务无响应、有订单在等待，或更新未能发送。',
  },
  status_reason_mail_warn: {
    fr: "Le serveur d'e-mail ne répond pas. Les tickets numériques attendront.",
    en: 'The e-mail server does not answer. Digital tickets will wait.',
    zh: '邮件服务器没有响应。电子小票将稍后发送。',
  },
  status_last_check: {
    fr: 'Dernière vérification : {time}',
    en: 'Last check: {time}',
    zh: '上次检查：{time}',
  },
  status_never_checked: { fr: 'Pas encore vérifié', en: 'Not checked yet', zh: '尚未检查' },
  status_sheet_close: { fr: 'Fermer', en: 'Close', zh: '关闭' },
  fdm_closes_in: { fr: 'se ferme dans {s} s', en: 'closes in {s} s', zh: '{s} 秒后关闭' },
  fdm_retry_in: {
    fr: 'nouvel essai automatique dans {s} s',
    en: 'automatic retry in {s} s',
    zh: '{s} 秒后自动重试',
  },
  fdm_retry_now: { fr: 'Réessayer maintenant', en: 'Retry now', zh: '立即重试' },

  // Order screen (Pili)
  vat: { fr: 'TVA', en: 'VAT', zh: '增值税' },
  qty_less: { fr: 'Un de moins', en: 'One less', zh: '减一' },
  qty_more: { fr: 'Un de plus', en: 'One more', zh: '加一' },
  line_remove: { fr: 'Retirer la ligne', en: 'Remove the line', zh: '删除此行' },
  // Dense cart (UX audit C2): the kitchen mark of a line and its short delete label.
  line_delete: { fr: 'Supprimer', en: 'Delete', zh: '删除' },
  line_state_sent: { fr: 'Envoyée en cuisine', en: 'Sent to the kitchen', zh: '已送厨房' },
  line_state_pending: { fr: 'Pas encore envoyée', en: 'Not sent yet', zh: '尚未送出' },
  line_select: {
    fr: 'Afficher les actions de la ligne',
    en: 'Show the line actions',
    zh: '显示此行操作',
  },
  not_sent_to_kitchen: {
    fr: 'Pas encore en cuisine',
    en: 'Not sent to the kitchen yet',
    zh: '未送厨房',
  },
  send_to_kitchen: { fr: 'Envoyer en cuisine', en: 'Send to kitchen', zh: '送厨房' },
  send_lines_one: { fr: '1 ligne', en: '1 line', zh: '1 行' },
  send_lines_other: { fr: '{n} lignes', en: '{n} lines', zh: '{n} 行' },
  // "Plus" menu of the cart header: the rare cart-level actions.
  cart_more: { fr: 'Plus', en: 'More', zh: '更多' },
  cart_more_title: { fr: 'Autres actions', en: 'More actions', zh: '更多操作' },
  cart_more_close: { fr: 'Fermer', en: 'Close', zh: '关闭' },
  sent_to_kitchen: {
    fr: 'Envoyé en cuisine · {n} articles',
    en: 'Sent to the kitchen · {n} items',
    zh: '已送厨房 · {n} 件',
  },

  // Moving an order to another table (event P, cost center change), UX audit C8:
  // one verb "Déplacer", the move happens at once and a toast offers "Annuler".
  transfer_table: { fr: 'Déplacer', en: 'Move', zh: '移动' },
  transfer_pick_target: {
    fr: 'Choisissez la table libre',
    en: 'Pick the free table',
    zh: '请选择空桌',
  },
  transfer_no_free: { fr: 'Aucune table libre', en: 'No free table', zh: '没有空桌' },
  // Table zones and covers (UX audit T1, T5)
  zone_other: { fr: 'Autres tables', en: 'Other tables', zh: '其他桌位' },
  covers_add: { fr: 'Couverts', en: 'Covers', zh: '人数' },
  covers_one: { fr: '1 couvert', en: '1 cover', zh: '1位客人' },
  covers_n: { fr: '{n} couverts', en: '{n} covers', zh: '{n}位客人' },
  covers_title: {
    fr: 'Couverts : de 1 à 30, 0 pour effacer',
    en: 'Covers: 1 to 30, 0 to clear',
    zh: '用餐人数：1至30，0为清除',
  },
  table_covers_short: { fr: '{n} couv.', en: '{n} cov.', zh: '{n}位' },
  transfer_moved: {
    fr: 'Table {from} déplacée en {to}',
    en: 'Table {from} moved to {to}',
    zh: '{from} 号桌已移到 {to} 号桌',
  },
  transfer_undo: { fr: 'Annuler', en: 'Undo', zh: '撤销' },
  transfer_mode: { fr: 'Déplacer', en: 'Move', zh: '移动' },
  transfer_pick_source: {
    fr: 'Touchez la table à déplacer',
    en: 'Tap the table to move',
    zh: '点按要移动的桌子',
  },
  // Long press on an occupied table card: its action sheet (UX audit T7)
  table_sheet_open: { fr: 'Ouvrir', en: 'Open', zh: '打开' },
  table_sheet_pay: { fr: 'Payer', en: 'Pay', zh: '结账' },
  table_sheet_close: { fr: 'Fermer', en: 'Close', zh: '关闭' },
  transfer_pick_free: {
    fr: 'Table {from} : touchez la table libre',
    en: 'Table {from}: tap the free table',
    zh: '{from} 号桌：点按空桌',
  },

  // Discount at the till (manager, PIN): order discount or a free line
  discount_button: { fr: 'Remise', en: 'Discount', zh: '折扣' },
  discount_title: { fr: 'Remise sur la commande', en: 'Order discount', zh: '订单折扣' },
  discount_tab_percent: { fr: '%', en: '%', zh: '%' },
  discount_tab_amount: { fr: 'Montant', en: 'Amount', zh: '金额' },
  discount_tab_free: { fr: 'Offert', en: 'Free', zh: '免费' },
  discount_custom_percent: { fr: 'Autre pourcentage', en: 'Other percent', zh: '其他百分比' },
  discount_custom_amount: { fr: 'Montant de la remise', en: 'Discount amount', zh: '折扣金额' },
  discount_free_note: {
    fr: 'Toute la commande est offerte : le ticket est à 0,00 €.',
    en: 'The whole order is free: the ticket is 0.00 €.',
    zh: '整单免费：小票金额为 0,00 €。',
  },
  discount_reason: { fr: 'Motif', en: 'Reason', zh: '原因' },
  discount_reason_commercial_gesture: {
    fr: 'Geste commercial',
    en: 'Goodwill gesture',
    zh: '商业礼遇',
  },
  discount_reason_staff_meal: { fr: 'Repas du personnel', en: 'Staff meal', zh: '员工餐' },
  discount_reason_service_issue: { fr: 'Problème de service', en: 'Service issue', zh: '服务问题' },
  discount_reason_other: { fr: 'Autre', en: 'Other', zh: '其他' },
  discount_reason_text_add: { fr: 'Ajouter une précision', en: 'Add a detail', zh: '添加说明' },
  discount_reason_text_title: {
    fr: 'Précision du motif (facultatif)',
    en: 'Reason detail (optional)',
    zh: '原因说明（可选）',
  },
  discount_reason_text_placeholder: {
    fr: 'Ex. : plat froid',
    en: 'E.g. cold dish',
    zh: '例如：菜凉了',
  },
  discount_preview: {
    fr: 'Total {from} € → {to} €',
    en: 'Total {from} € → {to} €',
    zh: '合计 {from} € → {to} €',
  },
  discount_apply: { fr: 'Appliquer la remise', en: 'Apply discount', zh: '应用折扣' },
  discount_hint: {
    fr: 'La remise figure sur le ticket fiscal. Confirmez avec votre PIN.',
    en: 'The discount appears on the fiscal ticket. Confirm with your PIN.',
    zh: '折扣将显示在税务小票上。请输入PIN确认。',
  },
  discount_applied: { fr: 'Remise appliquée', en: 'Discount applied', zh: '折扣已应用' },
  discount_applied_pin_kept: {
    fr: 'Remise appliquée · code gardé {minutes} min pour cette commande',
    en: 'Discount applied · PIN kept {minutes} min for this order',
    zh: '折扣已应用 · 本单{minutes}分钟内无需再输入PIN',
  },
  discount_removed: { fr: 'Remise retirée', en: 'Discount removed', zh: '折扣已取消' },
  discount_remove: { fr: 'Retirer la remise', en: 'Remove discount', zh: '取消折扣' },
  discount_remove_hint: {
    fr: "Le prix d'origine est rétabli. Confirmez avec votre PIN.",
    en: 'The original price is restored. Confirm with your PIN.',
    zh: '将恢复原价。请输入PIN确认。',
  },
  discount_offer: { fr: 'Offrir', en: 'Give free', zh: '免费赠送' },
  discount_offer_title: { fr: 'Offrir la ligne', en: 'Give the line free', zh: '整行免费' },
  discount_registration_failed: {
    fr: "Remise enregistrée, mais l'envoi au module fiscal a échoué : il sera refait à la prochaine commande.",
    en: 'Discount saved, but registering it with the fiscal module failed: it is retried with the next order.',
    zh: '折扣已保存，但提交税务模块失败：将在下次下单时重试。',
  },
  note_button: { fr: 'Note', en: 'Note', zh: '备注' },
  note_title: { fr: 'Note pour la cuisine', en: 'Kitchen note', zh: '厨房备注' },
  note_placeholder: { fr: 'Ex. : sans wasabi', en: 'E.g. no wasabi', zh: '例如：不要芥末' },
  note_hint_now: {
    fr: 'Imprimée en cuisine maintenant',
    en: 'Printed in the kitchen now',
    zh: '将立即在厨房打印',
  },
  note_hint_with_order: {
    fr: 'Imprimée en cuisine avec la commande',
    en: 'Printed in the kitchen with the order',
    zh: '将随订单在厨房打印',
  },
  keypad_space: { fr: 'Espace', en: 'Space', zh: '空格' },

  // Idle lock (UX audit L4)
  idle_lock_warning: {
    fr: "Verrouillage dans {s} s · touchez l'écran pour rester connecté",
    en: 'Locking in {s} s · touch the screen to stay signed in',
    zh: '{s} 秒后锁定 · 触摸屏幕保持登录',
  },
  idle_locked_notice: {
    fr: "Caisse verrouillée après {min} min d'inactivité",
    en: 'Till locked after {min} min of inactivity',
    zh: '收银机因 {min} 分钟无操作已自动锁定',
  },

  // Tables screen (Pili)
  takeaway_started_at: { fr: 'Commencée à {time}', en: 'Started at {time}', zh: '{time} 开始' },

  // Login screen (Pili)
  who_are_you: { fr: 'Qui êtes-vous ?', en: 'Who are you?', zh: '您是谁？' },
  pin_code: { fr: 'Code PIN', en: 'PIN code', zh: 'PIN码' },
  pin_auto_hint: {
    fr: 'connexion au 4ᵉ chiffre',
    en: 'logs in at the 4th digit',
    zh: '输入第4位数字即登录',
  },
  other_person_insz: {
    fr: 'Autre personne (INSZ)',
    en: 'Someone else (INSZ)',
    zh: '其他人 (INSZ)',
  },
  on_shift_since: { fr: 'en service · {time}', en: 'on shift · {time}', zh: '上班中 · {time}' },
  off_shift: { fr: 'hors service', en: 'off shift', zh: '未上班' },
  end_shift: { fr: 'Fin de service', en: 'End shift', zh: '下班' },
  end_shift_hint: {
    fr: 'le code PIN termine le service',
    en: 'the PIN ends the shift',
    zh: '输入PIN即下班',
  },
  shift_ended: {
    fr: 'Service terminé · {name}',
    en: 'Shift ended · {name}',
    zh: '已下班 · {name}',
  },
  check_title: { fr: 'Démarrage', en: 'Start-up', zh: '启动检查' },
  check_ticket_printer: { fr: 'Imprimante ticket', en: 'Ticket printer', zh: '小票打印机' },
  check_kitchen_printer: { fr: 'Imprimante cuisine', en: 'Kitchen printer', zh: '厨房打印机' },
  check_payment_terminal: { fr: 'Terminal de paiement', en: 'Payment terminal', zh: '支付终端' },
  check_payment_busy: { fr: 'paiement en cours', en: 'payment in progress', zh: '支付进行中' },
  check_email: { fr: 'Email tickets', en: 'Email receipts', zh: '电子小票' },
  check_connected: { fr: 'connecté', en: 'connected', zh: '已连接' },
  check_not_connected: { fr: 'non connecté', en: 'not connected', zh: '未连接' },
  check_offline: { fr: 'hors ligne', en: 'offline', zh: '离线' },
  check_warning: { fr: 'avertissement', en: 'warning', zh: '警告' },
  check_ready: { fr: 'prête', en: 'ready', zh: '就绪' },
  check_unreachable: { fr: 'injoignable', en: 'unreachable', zh: '无法连接' },
  check_reachable: { fr: 'joignable', en: 'reachable', zh: '可连接' },
  check_not_configured: { fr: 'non configuré', en: 'not configured', zh: '未配置' },
  // The 14 EU allergens (Regulation 1169/2011, Annex II), in Annex order.
  allergen_gluten: {
    fr: 'Céréales contenant du gluten',
    en: 'Cereals containing gluten',
    zh: '含麸质的谷物',
  },
  allergen_crustaceans: { fr: 'Crustacés', en: 'Crustaceans', zh: '甲壳类' },
  allergen_eggs: { fr: 'Œufs', en: 'Eggs', zh: '蛋' },
  allergen_fish: { fr: 'Poissons', en: 'Fish', zh: '鱼' },
  allergen_peanuts: { fr: 'Arachides', en: 'Peanuts', zh: '花生' },
  allergen_soybeans: { fr: 'Soja', en: 'Soybeans', zh: '大豆' },
  allergen_milk: { fr: 'Lait', en: 'Milk', zh: '奶' },
  allergen_nuts: { fr: 'Fruits à coque', en: 'Nuts', zh: '坚果' },
  allergen_celery: { fr: 'Céleri', en: 'Celery', zh: '芹菜' },
  allergen_mustard: { fr: 'Moutarde', en: 'Mustard', zh: '芥末' },
  allergen_sesame: { fr: 'Sésame', en: 'Sesame', zh: '芝麻' },
  allergen_sulphites: { fr: 'Sulfites', en: 'Sulphites', zh: '亚硫酸盐' },
  allergen_lupin: { fr: 'Lupin', en: 'Lupin', zh: '羽扇豆' },
  allergen_molluscs: { fr: 'Mollusques', en: 'Molluscs', zh: '软体动物' },
  allergens_mode: { fr: 'Allergènes', en: 'Allergens', zh: '过敏原' },
  allergens_hint: {
    fr: 'Touchez un produit pour voir ses allergènes',
    en: 'Tap a product to see its allergens',
    zh: '点击商品查看其过敏原',
  },
  allergens_legend: { fr: 'Légende', en: 'Legend', zh: '图例' },
  allergens_title: { fr: 'Allergènes', en: 'Allergens', zh: '过敏原' },
  allergens_contains: { fr: 'Contient', en: 'Contains', zh: '含有' },
  allergens_traces: { fr: 'Traces possibles', en: 'May contain traces', zh: '可能含有微量' },
  allergens_none: { fr: 'Aucun allergène', en: 'No allergen', zh: '无过敏原' },
  allergens_unknown: {
    fr: 'Information non disponible, demandez au responsable',
    en: 'Information not available, ask the manager',
    zh: '暂无信息，请询问负责人',
  },
  allergens_options: { fr: 'Options', en: 'Options', zh: '选项' },
  allergens_print_one: { fr: 'Imprimer cette fiche', en: 'Print this sheet', zh: '打印此单' },
  allergens_print_all: {
    fr: 'Imprimer la carte complète',
    en: 'Print the full menu',
    zh: '打印完整菜单',
  },
  allergens_close: { fr: 'Fermer', en: 'Close', zh: '关闭' },
  allergens_printed: { fr: 'Fiche imprimée', en: 'Sheet printed', zh: '已打印' },
  allergens_print_failed: { fr: 'Fiche non imprimée', en: 'Sheet not printed', zh: '未能打印' },
  allergens_no_printer: {
    fr: 'Aucune imprimante configurée',
    en: 'No printer configured',
    zh: '未配置打印机',
  },
  allergens_nothing: {
    fr: 'Aucun produit à imprimer',
    en: 'No product to print',
    zh: '没有可打印的商品',
  },
  allergens_regulation: {
    fr: 'Règlement (UE) n° 1169/2011, annexe II',
    en: 'Regulation (EU) No 1169/2011, Annex II',
    zh: '欧盟法规 (EU) 1169/2011 附件二',
  },
  err_allergen_unknown: {
    fr: 'Allergène inconnu : {code}.',
    en: 'Unknown allergen: {code}.',
    zh: '未知过敏原：{code}。',
  },
  err_allergen_target_not_found: {
    fr: 'Produit ou option introuvable ({id}).',
    en: 'Product or option not found ({id}).',
    zh: '找不到商品或选项（{id}）。',
  },
  // Gift vouchers.
  err_gift_vouchers_disabled: {
    fr: 'Les bons cadeaux sont désactivés (Réglages).',
    en: 'Gift vouchers are switched off (Settings).',
    zh: '礼品券已关闭（设置）。',
  },
  err_gift_voucher_settings_invalid: {
    fr: 'Réglage des bons cadeaux invalide ({field}).',
    en: 'Invalid gift voucher setting ({field}).',
    zh: '礼品券设置无效（{field}）。',
  },
  err_gift_voucher_amount_invalid: {
    fr: 'Un bon cadeau vaut au moins 1,00 EUR et au plus {max} EUR.',
    en: 'A gift voucher is worth at least EUR 1.00 and at most EUR {max}.',
    zh: '礼品券面值最低 1.00 欧元，最高 {max} 欧元。',
  },
  err_gift_voucher_line_fixed: {
    fr: "La quantité d'un bon cadeau ne change pas : ajoutez un autre bon ou supprimez la ligne.",
    en: 'A gift voucher quantity cannot change: add another voucher or remove the line.',
    zh: '礼品券数量不能修改：请再添加一张或删除该行。',
  },
  err_gift_voucher_line_no_kitchen: {
    fr: "Un bon cadeau ne part pas en cuisine : il n'a pas de note.",
    en: 'A gift voucher never goes to the kitchen: it has no note.',
    zh: '礼品券不会送到厨房：无法设置备注。',
  },
  err_gift_voucher_not_found: {
    fr: 'Aucun bon cadeau avec ce code.',
    en: 'No gift voucher has this code.',
    zh: '没有此编号的礼品券。',
  },
  err_gift_voucher_code_invalid: {
    fr: 'Code invalide : 12 chiffres attendus, vérifiez la saisie.',
    en: 'Invalid code: 12 digits expected, check the entry.',
    zh: '编号无效：应为 12 位数字，请检查输入。',
  },
  err_gift_voucher_lookup_throttled: {
    fr: "Trop d'essais. Réessayez dans {seconds} secondes.",
    en: 'Too many tries. Try again in {seconds} seconds.',
    zh: '尝试次数过多，请 {seconds} 秒后重试。',
  },
  err_gift_voucher_not_usable: {
    fr: 'Ce bon cadeau ne peut pas être utilisé ici (annulé, ou émis en mode formation / normal).',
    en: 'This gift voucher cannot be used here (cancelled, or issued in training / normal mode).',
    zh: '此礼品券无法在此使用（已作废，或在培训/正常模式下发行）。',
  },
  err_line_needs_scale: {
    fr: 'Ce produit est vendu au poids : il passe par la balance.',
    en: 'This product is sold by weight: it goes through the scale.',
    zh: '此商品按重量销售：必须通过电子秤称重。',
  },
  err_line_options_fixed: {
    fr: 'Les options de cette ligne ne changent pas ici : supprimez-la et ajoutez-la à nouveau.',
    en: 'The options of this line cannot change here: remove it and add it again.',
    zh: '此行的选项不能在此修改：请删除后重新添加。',
  },
  err_line_weighed_fixed: {
    fr: "Le poids d'une pesée ne change pas : supprimez la ligne et pesez à nouveau.",
    en: 'A weighing cannot change: remove the line and weigh again.',
    zh: '称重结果不能修改：请删除该行并重新称重。',
  },
  err_refund_weighed_line_whole: {
    fr: 'Une pesée se rembourse en entier.',
    en: 'A weighing is refunded whole.',
    zh: '称重商品须整笔退款。',
  },
  err_bowl_option_fixed: {
    fr: 'Ce supplément suit son bol : supprimez le bol pour le changer.',
    en: 'This extra goes with its bowl: remove the bowl to change it.',
    zh: '此附加项随碗一起：如需修改，请删除该碗。',
  },
  err_refund_bowl_whole: {
    fr: 'Un bol se rembourse avec ses suppléments : cochez aussi son bouillon.',
    en: 'A bowl is refunded with its extras: tick its broth too.',
    zh: '碗须连同附加项一起退款：请同时勾选汤底。',
  },
  err_scale_not_configured: {
    fr: "Aucune balance n'est configurée sur cette caisse.",
    en: 'No scale is configured on this till.',
    zh: '此收银机未配置电子秤。',
  },
  err_scale_not_sold_by_weight: {
    fr: "Ce produit n'est pas vendu au poids.",
    en: 'This product is not sold by weight.',
    zh: '此商品不按重量销售。',
  },
  err_scale_busy: {
    fr: 'Une pesée est déjà en cours.',
    en: 'A weighing is already in progress.',
    zh: '正在进行另一次称重。',
  },
  err_scale_unreachable: {
    fr: "La balance ne répond pas. Vérifiez qu'elle est allumée et branchée.",
    en: 'The scale does not answer. Check that it is on and connected.',
    zh: '电子秤无响应。请检查是否已开机并连接。',
  },
  err_scale_below_min: {
    fr: "Poids sous le minimum de la balance : rien n'a été ajouté.",
    en: "Weight below the scale's minimum: nothing was added.",
    zh: '重量低于秤的最小称量：未添加任何商品。',
  },
  err_scale_underload: {
    fr: 'La balance indique une sous-charge. Videz le plateau et remettez-la à zéro.',
    en: 'The scale reports an underload. Empty the tray and zero it.',
    zh: '电子秤显示欠载。请清空秤盘并归零。',
  },
  err_scale_overload: {
    fr: 'La balance indique une surcharge : retirez du poids.',
    en: 'The scale reports an overload: take some weight off.',
    zh: '电子秤显示超载：请减少重量。',
  },
  err_scale_no_motion: {
    fr: "La balance n'a pas vu de mouvement depuis la dernière pesée. Retirez le produit et reposez-le.",
    en: 'The scale saw no movement since the last weighing. Lift the product and put it back.',
    zh: '自上次称重后秤未检测到变化。请拿起商品后重新放上。',
  },
  err_scale_price_refused: {
    fr: 'La balance refuse ce prix au kilo.',
    en: 'The scale refuses this price per kilo.',
    zh: '电子秤拒绝此每公斤价格。',
  },
  err_scale_error: {
    fr: "La balance signale une erreur : rien n'a été ajouté.",
    en: 'The scale reports an error: nothing was added.',
    zh: '电子秤报告错误：未添加任何商品。',
  },
  err_scale_check_failed: {
    fr: "La balance a refusé le contrôle du logiciel : aucune pesée n'est possible.",
    en: 'The scale refused the software check: no weighing is possible.',
    zh: '电子秤拒绝了软件校验：无法称重。',
  },
  err_scale_price_mismatch: {
    fr: "Le montant de la balance ne correspond pas au poids et au prix : rien n'a été ajouté.",
    en: "The scale's amount does not match the weight and the price: nothing was added.",
    zh: '电子秤的金额与重量和价格不符：未添加任何商品。',
  },
  err_scale_unit_unsupported: {
    fr: "La balance n'est pas réglée en kilogrammes.",
    en: 'The scale is not set to kilograms.',
    zh: '电子秤未设置为公斤。',
  },
  err_scale_cancelled: {
    fr: 'Pesée annulée.',
    en: 'Weighing cancelled.',
    zh: '称重已取消。',
  },
  err_scale_timed_out: {
    fr: "Aucun poids stable à temps : rien n'a été ajouté.",
    en: 'No stable weight in time: nothing was added.',
    zh: '未能及时获得稳定重量：未添加任何商品。',
  },
  err_scale_tare_invalid: {
    fr: 'La tare va de 0 à 9 999 g.',
    en: 'The tare goes from 0 to 9,999 g.',
    zh: '皮重范围为 0 至 9999 克。',
  },
  err_network_device_gone: {
    fr: "Cet appareil n'est plus proposé. Relancez la recherche.",
    en: 'This device is no longer offered. Search again.',
    zh: '该设备已不在列表中，请重新搜索。',
  },
  err_gift_voucher_expired: {
    fr: 'Ce bon cadeau a expiré.',
    en: 'This gift voucher has expired.',
    zh: '此礼品券已过期。',
  },
  err_gift_voucher_insufficient: {
    fr: 'Le montant dépasse le solde du bon cadeau.',
    en: 'The amount is more than the gift voucher balance.',
    zh: '金额超过礼品券余额。',
  },
  err_gift_voucher_payment_invalid: {
    fr: "Paiement par bon cadeau refusé : un bon, ou un chèque-repas, ne paie pas l'achat d'un bon cadeau, et un bon ne s'utilise qu'une fois par vente.",
    en: 'Gift voucher payment refused: a voucher or meal voucher cannot pay for a gift voucher, and a voucher is used once per sale.',
    zh: '礼品券支付被拒绝：礼品券或餐券不能用于购买礼品券，且每笔销售只能使用一次同一张礼品券。',
  },
  err_gift_voucher_used: {
    fr: 'Ce bon cadeau a déjà servi : sa vente ne peut pas être remboursée.',
    en: 'This gift voucher was already used: its sale cannot be refunded.',
    zh: '此礼品券已被使用：其销售不能退款。',
  },
  err_gift_vouchers_outstanding: {
    fr: 'Impossible de désactiver les bons cadeaux : {count} bon(s) vendu(s) peuvent encore être utilisés.',
    en: 'Gift vouchers cannot be switched off: {count} sold voucher(s) can still be used.',
    zh: '无法关闭礼品券：仍有 {count} 张已售礼品券可以使用。',
  },
  // Gift vouchers: selling one from the order screen
  gv_sell_button: { fr: 'Bon cadeau', en: 'Gift voucher', zh: '礼品券' },
  gv_sell_title: { fr: 'Vendre un bon cadeau', en: 'Sell a gift voucher', zh: '出售礼品券' },
  gv_sell_item: { fr: 'Montant du bon', en: 'Voucher amount', zh: '礼品券金额' },
  gv_line_badge: { fr: 'Bon', en: 'Voucher', zh: '券' },
  // Order entry by menu code (the code pad of the order screen)
  code_pad_toggle: { fr: 'Saisie code', en: 'Code entry', zh: '编号点菜' },
  code_pad_placeholder: { fr: 'Code du plat', en: 'Dish code', zh: '菜品编号' },
  code_pad_hint: {
    fr: 'Tapez le code, la grille se filtre. × pour une quantité.',
    en: 'Type the code, the grid filters. × for a quantity.',
    zh: '输入编号，菜单随之筛选。× 设置份数。',
  },
  code_pad_multiplier: {
    fr: 'Quantité {n} : tapez un code ou touchez un plat',
    en: 'Quantity {n}: type a code or tap a dish',
    zh: '{n} 份：输入编号或点选菜品',
  },
  code_pad_results: {
    fr: '{n} plats : continuez ou touchez le bon',
    en: '{n} dishes: keep typing or tap one',
    zh: '{n} 个菜品：继续输入或点选',
  },
  code_pad_no_result: {
    fr: 'Aucun plat avec ce code',
    en: 'No dish with this code',
    zh: '没有此编号的菜品',
  },
  code_pad_invalid: { fr: 'Saisie non comprise', en: 'Entry not understood', zh: '输入无效' },
  code_pad_unknown: {
    fr: 'Code inconnu : {code}',
    en: 'Unknown code: {code}',
    zh: '未知编号：{code}',
  },
  code_pad_ambiguous: {
    fr: 'Plusieurs plats ont le code {code}',
    en: 'Several dishes have the code {code}',
    zh: '多个菜品使用编号 {code}',
  },
  code_pad_no_multiplier: {
    fr: "Ce plat s'ajoute un par un",
    en: 'This dish is added one at a time',
    zh: '此菜品只能逐份添加',
  },
  code_pad_quantity: { fr: 'Quantité', en: 'Quantity', zh: '份数' },
  code_pad_clear: { fr: 'Effacer', en: 'Clear', zh: '清除' },
  code_pad_backspace: { fr: 'Retour arrière', en: 'Backspace', zh: '退格' },
}

// Webshop strings are merged only when HubRise is built in, so the
// certification bundle carries no webshop wording.
const screenMessages: Messages = {
  ...coreMessages,
  ...checkoutMessages,
  ...reportsMessages,
  ...settingsMessages,
}
const messages: Messages = { ...screenMessages, ...webshopMessages }

/** Whether `key` has a text (used to tell a known error code). */
export function hasMessage(key: string): boolean {
  return key in messages
}

export function useI18n() {
  const pos = usePosStore()

  /** `vars` fills `{name}` placeholders in the resolved string, e.g.
   * `t('delivery_outcome_sent', { hint: 'j***@e***.be' })`. */
  function t(key: string, vars?: Record<string, string | number>): string {
    const entry = Object.hasOwn(messages, key) ? messages[key] : undefined
    let value = entry === undefined ? key : (entry[pos.language] ?? entry.fr ?? key)
    if (vars) {
      for (const [name, v] of Object.entries(vars)) {
        value = value.replaceAll(`{${name}}`, String(v))
      }
    }
    return value
  }

  return { t }
}
