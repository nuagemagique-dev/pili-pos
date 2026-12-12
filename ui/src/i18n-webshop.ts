// Webshop (HubRise) UI strings, merged into the dictionary by i18n.ts.
import type { Messages } from './i18n'

export const webshopMessages: Messages = {
  // Settings, the integration switch.
  integrations_title: { fr: 'Intégrations', en: 'Integrations', zh: '集成' },
  integrations_hubrise_text: {
    fr: 'Commandes en ligne (Deliveroo, Uber Eats, webshop) signées par la caisse, menu repris du catalogue.',
    en: 'Online orders (Deliveroo, Uber Eats, webshop) signed by the till, menu taken from the catalog.',
    zh: '线上订单（Deliveroo、Uber Eats、网店）由收银机签署，菜单取自目录。',
  },
  integrations_on: { fr: 'Activé', en: 'On', zh: '已开启' },
  integrations_off: { fr: 'Désactivé', en: 'Off', zh: '已关闭' },
  integrations_turn_on: { fr: 'Activer', en: 'Switch on', zh: '开启' },
  integrations_turn_off: { fr: 'Désactiver', en: 'Switch off', zh: '关闭' },
  integrations_log: { fr: 'Historique', en: 'History', zh: '记录' },
  integrations_source_config: {
    fr: 'fichier de configuration',
    en: 'configuration file',
    zh: '配置文件',
  },
  integrations_source_admin: { fr: 'gérant {who}', en: 'manager {who}', zh: '经理 {who}' },
  integrations_settle_first: {
    fr: '{count} commande(s) en ligne à terminer.',
    en: '{count} online order(s) to settle.',
    zh: '{count} 个线上订单待处理。',
  },
  // Settings, HubRise panel.
  settings_hubrise_pending: {
    fr: '{count} en attente',
    en: '{count} pending',
    zh: '{count} 待处理',
  },
  online_orders: { fr: 'En ligne', en: 'Online', zh: '在线' },
  // WebshopOrdersView - one column per stage. The terminal statuses
  // (completed / rejected / cancelled) share the "Terminées" view
  // behind a button in the "Prêtes" column head.
  webshop_filter_done: { fr: 'Terminées', en: 'Done', zh: '已结束' },
  webshop_col_new: { fr: 'Nouvelles', en: 'New', zh: '新订单' },
  webshop_col_kitchen: { fr: 'En cuisine', en: 'In the kitchen', zh: '制作中' },
  webshop_col_ready: { fr: 'Prêtes', en: 'Ready', zh: '待取' },
  // Key time at the top right of a card
  webshop_time_ago: { fr: 'il y a {n} min', en: '{n} min ago', zh: '{n} 分钟前' },
  webshop_time_ready_at: { fr: 'prêt à {time}', en: 'ready at {time}', zh: '预计 {time}' },
  webshop_time_ready: { fr: 'prête {time}', en: 'ready {time}', zh: '{time} 已备好' },
  // The restaurant's own webshop, in place of a channel logo
  webshop_own_label: { fr: 'Webshop', en: 'Webshop', zh: '网店' },
  webshop_delay_label: { fr: 'Retarder', en: 'Delay', zh: '延迟' },
  webshop_action_reprint: { fr: 'Réimprimer', en: 'Reprint', zh: '重新打印' },

  // WebshopOrdersView - status shown on in-delivery and finished cards
  webshop_status_in_delivery: { fr: 'En livraison', en: 'In delivery', zh: '配送中' },
  webshop_status_completed: { fr: 'Terminée', en: 'Done', zh: '已完成' },
  webshop_status_rejected: { fr: 'Refusée', en: 'Rejected', zh: '已拒绝' },
  webshop_status_cancelled: { fr: 'Annulée', en: 'Cancelled', zh: '已取消' },

  // WebshopOrdersView - service type rendering
  webshop_service_delivery: { fr: 'Livraison', en: 'Delivery', zh: '外卖' },
  webshop_service_collection: { fr: 'À emporter', en: 'Pickup', zh: '自取' },
  webshop_service_eat_in: { fr: 'Sur place', en: 'Eat in', zh: '堂食' },
  webshop_service_unknown: { fr: '-', en: '-', zh: '-' },

  // WebshopOrdersView - primary + reject actions
  webshop_action_accept: { fr: 'Accepter', en: 'Accept', zh: '接受' },
  webshop_action_prepare: { fr: 'Préparer', en: 'Prepare', zh: '开始准备' },
  webshop_action_ready: { fr: 'Prête', en: 'Ready', zh: '完成' },
  webshop_action_out_for_delivery: {
    fr: 'En livraison',
    en: 'Out for delivery',
    zh: '出发配送',
  },
  webshop_action_complete: { fr: 'Terminer', en: 'Complete', zh: '结束' },
  webshop_action_reject: { fr: 'Refuser', en: 'Reject', zh: '拒绝' },
  // Refusing an order: confirmation with a reason (UX audit O1).
  webshop_reject_title: { fr: 'Refuser la commande ?', en: 'Reject the order?', zh: '拒绝订单？' },
  webshop_reject_message: {
    fr: 'La plateforme et le client seront prévenus du refus. Cette action est définitive.',
    en: 'The platform and the customer will be told of the refusal. This cannot be undone.',
    zh: '平台和顾客将收到拒绝通知。此操作无法撤销。',
  },
  webshop_reject_reason_label: { fr: 'Motif du refus', en: 'Reason', zh: '拒绝原因' },
  webshop_reject_reason_out_of_stock: {
    fr: 'Rupture de stock',
    en: 'Out of stock',
    zh: '缺货',
  },
  webshop_reject_reason_too_busy: {
    fr: 'Trop de commandes',
    en: 'Too many orders',
    zh: '订单太多',
  },
  webshop_reject_reason_closed: {
    fr: 'Restaurant fermé',
    en: 'Restaurant closed',
    zh: '餐厅已关门',
  },
  webshop_reject_reason_other: { fr: 'Autre', en: 'Other', zh: '其他' },
  webshop_reject_confirm: {
    fr: 'Refuser la commande',
    en: 'Reject the order',
    zh: '拒绝订单',
  },
  // An Apprenti (role waiter) cannot accept, reject, hand over or collect (UX audit L6).
  webshop_cashier_only: {
    fr: 'Réservé au serveur ou au gérant',
    en: 'Reserved for a server or a manager',
    zh: '仅限服务员或经理',
  },

  // WebshopOrdersView - row labels

  // WebshopOrdersView - state messages
  webshop_loading: { fr: 'Chargement…', en: 'Loading…', zh: '加载中…' },
  webshop_empty: {
    fr: 'Aucune commande à afficher.',
    en: 'No orders to show.',
    zh: '暂无订单',
  },

  // WebshopOrdersView - delay chips + print buttons + toasts
  webshop_action_print_kitchen: { fr: 'Ticket cuisine', en: 'Kitchen ticket', zh: '厨房单' },
  webshop_action_print_customer: { fr: 'Ticket client', en: 'Customer ticket', zh: '客单' },
  webshop_toast_delay_ok: {
    fr: 'Délai appliqué',
    en: 'Delay applied',
    zh: '已延迟',
  },
  webshop_toast_print_ok: {
    fr: "Ticket envoyé à l'imprimante",
    en: 'Sent to printer',
    zh: '已送至打印机',
  },
  webshop_toast_printer_missing: {
    fr: 'Imprimante non configurée',
    en: 'Printer not configured',
    zh: '未配置打印机',
  },
  status_orders: { fr: 'Commandes', en: 'Orders', zh: '订单' },
  // SettingsView - HubRise section
  hubrise_section_help: {
    fr: 'Toutes les commandes (sur place, à emporter, en ligne) transitent par HubRise pour les rapports centralisés.',
    en: 'All orders (dine-in, takeaway, online) go through HubRise for centralized reporting.',
    zh: '所有订单（堂食、外带、在线）均通过HubRise进行集中报表。',
  },
  hubrise_status_label: { fr: 'Statut', en: 'Status', zh: '状态' },
  hubrise_connected: { fr: 'Connecté', en: 'Connected', zh: '已连接' },
  hubrise_disconnected: { fr: 'Déconnecté', en: 'Disconnected', zh: '未连接' },
  hubrise_account_label: { fr: 'Compte', en: 'Account', zh: '账户' },
  hubrise_location_label: { fr: 'Établissement', en: 'Location', zh: '店铺' },
  hubrise_catalog_label: { fr: 'Catalogue', en: 'Catalog', zh: '菜单' },
  hubrise_disconnect_action: { fr: 'Déconnecter', en: 'Disconnect', zh: '断开' },
  hubrise_open_authorize_url: {
    fr: 'Se connecter à HubRise',
    en: 'Connect to HubRise',
    zh: '连接 HubRise',
  },
  hubrise_authorize_scan: {
    fr: "Scannez ce code avec un téléphone, connectez-vous à HubRise et choisissez l'établissement, puis tapez ci-dessous le code affiché.",
    en: 'Scan this code with a phone, log in to HubRise and pick the location, then type the code it shows below.',
    zh: '用手机扫描此二维码，登录 HubRise 并选择门店，然后在下方输入显示的代码。',
  },
  hubrise_code_placeholder: { fr: "Code d'autorisation", en: 'Authorization code', zh: '授权码' },
  hubrise_complete_connection: {
    fr: 'Valider la connexion',
    en: 'Complete connection',
    zh: '完成连接',
  },
  // Backend error codes of the HubRise integration (commands/errors.rs,
  // module `hubrise`).
  err_hubrise_not_connected: {
    fr: "HubRise n'est pas connecté.",
    en: 'HubRise is not connected.',
    zh: 'HubRise未连接。',
  },
  err_hubrise_order_unknown: {
    fr: 'Commande en ligne inconnue.',
    en: 'Unknown online order.',
    zh: '未知的在线订单。',
  },
  err_hubrise_status_not_allowed: {
    fr: 'Ce statut ne peut pas être choisi ici.',
    en: 'This status cannot be set here.',
    zh: '此处不能设置该状态。',
  },
  err_hubrise_time_invalid: { fr: 'Heure non valable.', en: 'Invalid time.', zh: '时间无效。' },
  err_hubrise_menu_managed: {
    fr: 'Le menu est géré par HubRise : modifiez-le là.',
    en: 'The menu is managed in HubRise: edit it there.',
    zh: '菜单由HubRise管理，请在那里修改。',
  },
  err_hubrise_open_orders: {
    fr: "Clôturez d'abord toutes les commandes ouvertes.",
    en: 'Close every open order first.',
    zh: '请先结清所有未结订单。',
  },
  err_webshop_training: {
    fr: 'Pas de commande en ligne en mode formation.',
    en: 'No online orders in training mode.',
    zh: '培训模式下不能处理在线订单。',
  },
  err_webshop_already_handled: {
    fr: 'Cette commande a déjà été traitée.',
    en: 'This order was already handled.',
    zh: '该订单已处理。',
  },
  err_webshop_needs_review: {
    fr: 'Commande à vérifier : elle ne correspond pas au menu.',
    en: 'Order to check: it does not match the menu.',
    zh: '订单需核对：与菜单不符。',
  },
  err_webshop_not_awaiting_payment: {
    fr: "Cette commande n'attend pas de paiement.",
    en: 'This order is not awaiting payment.',
    zh: '该订单无需收款。',
  },
  err_webshop_not_cancelled: {
    fr: 'Seule une commande signée puis annulée se rembourse ou se clôture.',
    en: 'Only a signed order that was then cancelled is refunded or closed.',
    zh: '只有已签署后被取消的订单才能退款或结清。',
  },
  err_webshop_payment_not_at_till: {
    fr: "Ce moyen de paiement n'est pas accepté en caisse.",
    en: 'This payment method is not taken at the till.',
    zh: '收银台不接受此支付方式。',
  },
  err_hubrise_channel_invalid: {
    fr: 'Réglage de canal non valable.',
    en: 'Invalid channel setting.',
    zh: '渠道设置无效。',
  },
  err_hubrise_nothing_pending: {
    fr: 'Aucun catalogue en attente.',
    en: 'No catalog is waiting.',
    zh: '没有待处理的菜单。',
  },
  // Fiscal side of an online order (signed by the FDM).
  webshop_badge_prepaid: { fr: 'Payée', en: 'Paid', zh: '已付款' },
  webshop_badge_unpaid: { fr: 'À encaisser', en: 'To collect', zh: '待收款' },
  webshop_review_title: { fr: 'À vérifier', en: 'To check', zh: '需核对' },
  webshop_action_resync: { fr: 'Resynchroniser', en: 'Resync', zh: '重新同步' },
  webshop_action_collect_cash: { fr: 'Encaisser espèces', en: 'Collect cash', zh: '现金收款' },
  webshop_action_collect_card: { fr: 'Encaisser carte', en: 'Collect card', zh: '刷卡收款' },
  webshop_action_refund: { fr: 'Rembourser', en: 'Refund', zh: '退款' },
  webshop_action_close_cancelled: { fr: 'Clôturer', en: 'Close', zh: '结清' },
  webshop_cancelled_refund: {
    fr: 'Annulée après la vente : remboursement à confirmer par un manager.',
    en: 'Cancelled after the sale: a manager confirms the refund.',
    zh: '售出后被取消：需经理确认退款。',
  },
  webshop_cancelled_close: {
    fr: 'Annulée après enregistrement : à clôturer (ticket à 0,00 €).',
    en: 'Cancelled after registration: close it (0.00 EUR ticket).',
    zh: '登记后被取消：请结清（0.00 欧元小票）。',
  },
  webshop_manager_needed: {
    fr: 'Un manager doit se connecter pour rembourser.',
    en: 'A manager must log in to refund.',
    zh: '需经理登录才能退款。',
  },
  webshop_status_refunded: { fr: 'Remboursée', en: 'Refunded', zh: '已退款' },
  webshop_changed_after_signing: {
    fr: 'Modifiée après la vente : la vente signée reste valable.',
    en: 'Changed after the sale: the signed sale stands.',
    zh: '售出后被修改：已签署的销售仍有效。',
  },
  webshop_attention_unknown_channel: {
    fr: 'Canal inconnu : à configurer dans les réglages.',
    en: 'Unknown channel: set it up in Settings.',
    zh: '未知渠道：请在设置中配置。',
  },
  webshop_attention_missing_service_type: {
    fr: 'Type de service manquant.',
    en: 'Service type missing.',
    zh: '缺少服务类型。',
  },
  webshop_attention_no_items: { fr: 'Aucun article.', en: 'No items.', zh: '没有商品。' },
  webshop_attention_item_without_ref: {
    fr: 'Article sans référence.',
    en: 'Item without a reference.',
    zh: '商品缺少编号。',
  },
  webshop_attention_unknown_product: {
    fr: 'Produit absent du menu.',
    en: 'Product not on the menu.',
    zh: '菜单中没有该产品。',
  },
  webshop_attention_unknown_option: {
    fr: 'Option absente du menu.',
    en: 'Option not on the menu.',
    zh: '菜单中没有该选项。',
  },
  webshop_attention_unknown_charge: {
    fr: 'Frais absents du menu.',
    en: 'Charge not on the menu.',
    zh: '菜单中没有该费用。',
  },
  webshop_attention_sold_by_weight: {
    fr: 'Produit vendu au poids : personne ne le pèse à distance.',
    en: 'Product sold by weight: nobody weighs it from a distance.',
    zh: '按重量销售的商品：无法远程称重。',
  },
  webshop_attention_fractional_quantity: {
    fr: 'Quantité non entière.',
    en: 'Quantity not a whole number.',
    zh: '数量不是整数。',
  },
  webshop_attention_bad_price: {
    fr: 'Prix illisible.',
    en: 'Unreadable price.',
    zh: '价格无法识别。',
  },
  webshop_attention_vat_mismatch: {
    fr: 'TVA différente du menu.',
    en: 'VAT differs from the menu.',
    zh: '增值税与菜单不符。',
  },
  webshop_attention_discount: {
    fr: 'Remise plus grande que les produits.',
    en: 'Discount larger than the products.',
    zh: '折扣超过商品金额。',
  },
  webshop_attention_total_mismatch: {
    fr: 'Les lignes ne font pas le total.',
    en: 'Lines do not add up to the total.',
    zh: '明细与总额不符。',
  },
  webshop_attention_payment_unclear: {
    fr: 'Paiement incertain.',
    en: 'Payment unclear.',
    zh: '付款情况不明。',
  },
  // Settings: the HubRise catalog and channels.
  hubrise_menu_managed_banner: {
    fr: 'Menu géré par HubRise : les produits se modifient dans HubRise.',
    en: 'Menu managed by HubRise: edit products in HubRise.',
    zh: '菜单由HubRise管理：请在HubRise中修改产品。',
  },
  hubrise_catalog_title: { fr: 'Catalogue', en: 'Catalog', zh: '菜单' },
  hubrise_catalog_synced: { fr: 'Synchronisé {time}', en: 'Synced {time}', zh: '{time} 已同步' },
  hubrise_catalog_never: { fr: 'Jamais synchronisé', en: 'Never synced', zh: '从未同步' },
  hubrise_catalog_rejected: {
    fr: 'Catalogue refusé : le menu précédent reste en place.',
    en: 'Catalog refused: the previous menu stays.',
    zh: '菜单被拒绝：保留原菜单。',
  },
  hubrise_catalog_sync_ok: { fr: 'Catalogue synchronisé', en: 'Catalog synced', zh: '菜单已同步' },
  hubrise_adoption_title: { fr: 'Reprise du menu', en: 'Menu take-over', zh: '接管菜单' },
  hubrise_adoption_help: {
    fr: 'HubRise va remplacer le menu. Les produits cochés gardent leur historique ; les autres sont désactivés.',
    en: 'HubRise will replace the menu. Ticked products keep their history; the others are deactivated.',
    zh: 'HubRise将替换菜单。勾选的产品保留历史，其余将停用。',
  },
  hubrise_adoption_none: {
    fr: 'Aucun produit local ne correspond (même nom et même prix).',
    en: 'No local product matches (same name and price).',
    zh: '没有匹配的本地产品（名称和价格相同）。',
  },
  hubrise_adoption_action: { fr: 'Reprendre le menu', en: 'Take over the menu', zh: '接管菜单' },
  hubrise_channels_title: { fr: 'Canaux', en: 'Channels', zh: '渠道' },
  hubrise_channel_platform: { fr: 'Plateforme', en: 'Platform', zh: '平台' },
  hubrise_channel_webshop: { fr: 'Webshop', en: 'Webshop', zh: '网店' },
  hubrise_channel_charges_include: { fr: 'Frais inclus', en: 'Charges included', zh: '含费用' },
  hubrise_channel_charges_exclude: { fr: 'Frais exclus', en: 'Charges excluded', zh: '不含费用' },
  hubrise_channel_add: { fr: 'Ajouter un canal', en: 'Add a channel', zh: '添加渠道' },
  hubrise_channel_name: { fr: 'Nom du canal', en: 'Channel name', zh: '渠道名称' },
  hubrise_channel_saved: {
    fr: 'Canal enregistré ({count} commande(s) débloquée(s))',
    en: 'Channel saved ({count} order(s) released)',
    zh: '渠道已保存（{count} 个订单已放行）',
  },
  hubrise_health_auth: {
    fr: 'HubRise refuse la connexion : reconnectez-vous.',
    en: 'HubRise refuses the connection: reconnect.',
    zh: 'HubRise拒绝连接：请重新连接。',
  },
  hubrise_health_outbox: {
    fr: '{count} envoi(s) vers HubRise en attente',
    en: '{count} update(s) waiting for HubRise',
    zh: '{count} 个更新等待发送到HubRise',
  },
  hubrise_health_parked: {
    fr: '{count} message(s) HubRise non traité(s)',
    en: '{count} HubRise message(s) not handled',
    zh: '{count} 条HubRise消息未处理',
  },
  webshop_stale_alarm: {
    fr: '{count} commande(s) en ligne attendent depuis plus de 5 minutes',
    en: '{count} online order(s) waiting for over 5 minutes',
    zh: '{count} 个在线订单已等待超过5分钟',
  },
  // The banner under the header of every staff screen (UX audit O3).
  online_late_one: {
    fr: '1 commande en ligne attend depuis plus de 5 min',
    en: '1 online order has been waiting for over 5 min',
    zh: '有 1 个在线订单已等待超过5分钟',
  },
  online_late_many: {
    fr: '{count} commandes en ligne attendent depuis plus de 5 min',
    en: '{count} online orders have been waiting for over 5 min',
    zh: '有 {count} 个在线订单已等待超过5分钟',
  },
  online_late_view: { fr: 'Voir', en: 'View', zh: '查看' },
  // A refused catalog's issues.
  catalog_issue_empty_key: { fr: 'Référence vide', en: 'Empty reference', zh: '编号为空' },
  catalog_issue_duplicate_key: {
    fr: 'Référence en double',
    en: 'Duplicate reference',
    zh: '编号重复',
  },
  catalog_issue_unknown_category: {
    fr: 'Catégorie inconnue',
    en: 'Unknown category',
    zh: '未知类别',
  },
  catalog_issue_missing_name: { fr: 'Nom manquant', en: 'Missing name', zh: '缺少名称' },
  catalog_issue_name_too_long: { fr: 'Nom trop long', en: 'Name too long', zh: '名称过长' },
  catalog_issue_unknown_language: { fr: 'Langue inconnue', en: 'Unknown language', zh: '未知语言' },
  catalog_issue_negative_price: { fr: 'Prix négatif', en: 'Negative price', zh: '价格为负' },
  catalog_issue_min_above_max: {
    fr: 'Minimum au-dessus du maximum',
    en: 'Minimum above maximum',
    zh: '最小值大于最大值',
  },
  catalog_issue_nothing_to_sell: { fr: 'Rien à vendre', en: 'Nothing to sell', zh: '没有可售商品' },
  catalog_issue_bad_price: { fr: 'Prix illisible', en: 'Unreadable price', zh: '价格无法识别' },
  catalog_issue_unknown_vat_rate: {
    fr: 'Taux de TVA inconnu',
    en: 'Unknown VAT rate',
    zh: '未知增值税率',
  },
  catalog_issue_vat_mismatch: {
    fr: 'TVA livraison et emporter différentes',
    en: 'Delivery and collection VAT differ',
    zh: '外送与自取增值税不同',
  },
  catalog_issue_missing_vat: { fr: 'TVA manquante', en: 'Missing VAT', zh: '缺少增值税' },
  catalog_issue_unknown_option_list: {
    fr: "Liste d'options inconnue",
    en: 'Unknown option list',
    zh: '未知选项列表',
  },
  catalog_issue_unknown_allergen: {
    fr: 'Allergène inconnu (une étiquette allergen: ou traces: est mal écrite)',
    en: 'Unknown allergen (an allergen: or traces: tag is misspelt)',
    zh: '未知过敏原（allergen: 或 traces: 标签拼写有误）',
  },
  // Option picker on the order screen.
  modifier_title: { fr: 'Options', en: 'Options', zh: '选项' },
  modifier_required: { fr: 'Choisir {min}', en: 'Pick {min}', zh: '请选 {min} 项' },
  modifier_range: { fr: '{min} à {max}', en: '{min} to {max}', zh: '{min} 至 {max} 项' },
  modifier_up_to: { fr: "Jusqu'à {max}", en: 'Up to {max}', zh: '最多 {max} 项' },
  modifier_optional: { fr: 'Facultatif', en: 'Optional', zh: '可选' },
  modifier_add: { fr: 'Ajouter', en: 'Add', zh: '添加' },
  modifier_weigh: { fr: 'Peser', en: 'Weigh', zh: '称重' },
  modifier_per_kilo: { fr: '{price} € / kg', en: '{price} € / kg', zh: '{price} € / 公斤' },
  err_modifier_unknown: {
    fr: 'Option inconnue pour ce produit.',
    en: 'Unknown option for this product.',
    zh: '该产品没有此选项。',
  },
  err_modifier_count: {
    fr: '« {group} » : choisir entre {min} et {max}.',
    en: '"{group}": pick between {min} and {max}.',
    zh: '「{group}」：请选 {min} 至 {max} 项。',
  },
  err_hubrise_disabled: {
    fr: 'HubRise est désactivé sur cette caisse.',
    en: 'HubRise is switched off on this till.',
    zh: '此收银机已关闭 HubRise。',
  },
  err_hubrise_not_configured: {
    fr: "HubRise n'est pas configuré sur cette caisse : ajoutez la section « hubrise » de pos.json.",
    en: 'HubRise is not set up on this till: add the "hubrise" section of pos.json.',
    zh: '此收银机未配置 HubRise：请在 pos.json 中添加 “hubrise” 部分。',
  },
  err_hubrise_secret_unreadable: {
    fr: 'Le secret HubRise est illisible : vérifiez hubrise.client_secret_file dans pos.json.',
    en: 'The HubRise secret cannot be read: check hubrise.client_secret_file in pos.json.',
    zh: '无法读取 HubRise 密钥：请检查 pos.json 中的 hubrise.client_secret_file。',
  },
  err_hubrise_oauth_failed: {
    fr: 'HubRise a refusé ce code ou ne répond pas : vérifiez le code et la connexion, puis réessayez. Détail : {detail}',
    en: 'HubRise refused this code or did not answer: check the code and the connection, then try again. Detail: {detail}',
    zh: 'HubRise 拒绝了此代码或没有响应：请检查代码和网络后重试。详情：{detail}',
  },
  err_hubrise_unreachable: {
    fr: "Le serveur des commandes en ligne ne répond pas : la caisse continue sans lui, réessayez plus tard. Détail : {detail}",
    en: 'The online orders server does not answer: the till carries on without it, try again later. Detail: {detail}',
    zh: '线上订单服务器没有响应：收银机照常工作，请稍后重试。详情：{detail}',
  },
  err_hubrise_online_orders_open: {
    fr: "Terminez d'abord les {count} commande(s) en ligne en cours.",
    en: 'First settle the {count} online order(s) in progress.',
    zh: '请先处理 {count} 个进行中的线上订单。',
  },
  err_refund_discounted_line: {
    fr: 'Ligne vendue avec une remise : remboursez la commande entière.',
    en: 'Line sold with a discount: refund the whole order.',
    zh: '此行有折扣：请退整单。',
  },
  err_modifier_open_price: {
    fr: "Un produit à prix libre n'a pas d'options.",
    en: 'A free-price product has no options.',
    zh: '自定价产品没有选项。',
  },
}
