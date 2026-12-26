// Webshop (HubRise) UI strings, merged into the dictionary by i18n.ts.
import type { Messages } from './i18n'

export const webshopMessages: Messages = {
  // Settings, the integration switch.
  integrations_title: { fr: 'Intégrations', en: 'Integrations', zh: '集成' },
  integrations_hubrise_text: {
    fr: 'Commandes en ligne (Takeaway.com, Deliveroo, Uber Eats, webshop) reçues par le serveur Pili et signées par le POS ; la carte reste celle du POS.',
    en: 'Online orders (Takeaway.com, Deliveroo, Uber Eats, webshop) received through the Pili server and signed by the till; the menu stays the till’s own.',
    zh: '线上订单（Takeaway.com、Deliveroo、Uber Eats、网店）经 Pili 服务器接收并由收银机签署；菜单仍以收银机为准。',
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
  // Settings, online orders panel.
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
  // The same age alone, in large figures on the Android card
  webshop_time_waiting: { fr: '{n} min', en: '{n} min', zh: '{n} 分钟' },
  // The time a customer asked for, on an order not answered yet
  webshop_time_requested: {
    fr: 'Demandée pour {time}',
    en: 'Requested for {time}',
    zh: '要求 {time}',
  },
  webshop_time_ready_at: { fr: 'prêt à {time}', en: 'ready at {time}', zh: '预计 {time}' },
  webshop_time_ready: { fr: 'prête {time}', en: 'ready {time}', zh: '{time} 已备好' },
  // The restaurant's own webshop, in place of a channel logo
  webshop_own_label: { fr: 'Webshop', en: 'Webshop', zh: '网店' },
  webshop_delay_label: { fr: 'Retarder', en: 'Delay', zh: '延迟' },
  webshop_delay_current: {
    fr: 'Heure annoncée au client : {time}',
    en: 'Time given to the customer: {time}',
    zh: '已告知顾客的时间：{time}',
  },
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
  // The same button with the time it promises to the customer
  webshop_action_accept_at: {
    fr: 'Accepter · prête à {time}',
    en: 'Accept · ready at {time}',
    zh: '接受 · {time} 备好',
  },
  webshop_action_prepare: { fr: 'Commencer', en: 'Start', zh: '开始制作' },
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

  // A long order shows its first items; this button shows the others or hides them again.
  webshop_items_more: {
    fr: 'Voir les {count} articles',
    en: 'Show all {count} items',
    zh: '查看全部 {count} 项',
  },
  // An option the customer took out of the product; {name} never holds its own "sans".
  webshop_option_removed: { fr: 'SANS {name}', en: 'WITHOUT {name}', zh: '不要 {name}' },
  webshop_above_one: {
    fr: '1 commande plus urgente au-dessus',
    en: '1 more urgent order above',
    zh: '上方有 1 个更急的订单',
  },
  webshop_above_many: {
    fr: '{count} commandes plus urgentes au-dessus',
    en: '{count} more urgent orders above',
    zh: '上方有 {count} 个更急的订单',
  },
  webshop_items_less: { fr: 'Réduire la liste', en: 'Show fewer items', zh: '收起列表' },

  // What came with the order besides the food, and whom to call about it.
  webshop_extras: { fr: 'Extras : {list}', en: 'Extras: {list}', zh: '附加物品：{list}' },
  webshop_cash_change: {
    fr: 'Rendre {change} € sur {given} €',
    en: 'Give {change} € back on {given} €',
    zh: '收 {given} €，找零 {change} €',
  },
  webshop_phone_customer: {
    fr: 'Client : {phone}',
    en: 'Customer: {phone}',
    zh: '顾客电话：{phone}',
  },
  // A platform gives the number of its own support, never the customer's.
  webshop_phone_support: {
    fr: 'Support {source} : {phone}',
    en: '{source} support: {phone}',
    zh: '{source} 客服：{phone}',
  },
  webshop_phone_code: {
    fr: 'code à donner : {code}',
    en: 'code to give: {code}',
    zh: '需提供的代码：{code}',
  },
  webshop_kitchen_missing: {
    fr: 'Ticket cuisine non imprimé',
    en: 'Kitchen ticket not printed',
    zh: '厨房单未打印',
  },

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
  // Encaisser carte: more was approved on the terminal than the order costs.
  webshop_eft_overpaid: {
    fr: 'Paiements carte approuvés ({paid} €) supérieurs au total de la commande ({total} €) : rien n’est enregistré. Appelez un responsable.',
    en: 'Approved card payments ({paid} €) exceed the order total ({total} €): nothing is recorded. Call a manager.',
    zh: '已批准的刷卡金额（{paid} €）超过订单总额（{total} €）：未登记任何内容。请联系经理。',
  },
  webshop_toast_printer_missing: {
    fr: 'Imprimante non configurée',
    en: 'Printer not configured',
    zh: '未配置打印机',
  },
  status_orders: { fr: 'Commandes', en: 'Orders', zh: '订单' },
  // SettingsView - online orders section (through pili-api)
  online_orders_title: { fr: 'Commandes en ligne', en: 'Online orders', zh: '线上订单' },
  online_orders_not_set_up: { fr: 'Non configuré', en: 'Not set up', zh: '未设置' },
  online_orders_link_ok: { fr: 'Liaison OK', en: 'Link OK', zh: '连接正常' },
  online_orders_link_problem: { fr: 'Problème de liaison', en: 'Link problem', zh: '连接有问题' },
  online_orders_setup_help: {
    fr: "Les commandes en ligne arrivent par le serveur Pili. L'installateur doit l'ajouter à la configuration de la caisse.",
    en: 'Online orders come through the Pili server. The installer has to add it to the till configuration.',
    zh: '线上订单通过 Pili 服务器送达。需要安装人员把它加入收银机的配置。',
  },
  online_orders_last_pull: {
    fr: 'Dernière réception',
    en: 'Last received',
    zh: '最近接收',
  },
  online_orders_never: { fr: 'Jamais', en: 'Never', zh: '从未' },
  online_orders_auth: {
    fr: "Le serveur Pili refuse la clé de cette caisse : l'installateur doit la remplacer.",
    en: 'The Pili server refuses this till’s key: the installer has to replace it.',
    zh: 'Pili 服务器拒绝了本收银机的密钥：需要安装人员更换。',
  },
  online_orders_pull_failed: {
    fr: 'La dernière réception a échoué, la caisse réessaie toute seule.',
    en: 'The last pull failed, the till tries again by itself.',
    zh: '最近一次接收失败，收银机会自动重试。',
  },
  online_orders_failed: {
    fr: '{count} commande(s) illisible(s) mise(s) de côté : prévenez le support.',
    en: '{count} unreadable order(s) set aside: tell support.',
    zh: '{count} 个无法读取的订单已搁置：请联系技术支持。',
  },
  online_orders_pull: {
    fr: 'Actualiser les commandes',
    en: 'Refresh orders',
    zh: '刷新订单',
  },
  online_orders_pulled: {
    fr: '{count} commande(s) reçue(s)',
    en: '{count} order(s) received',
    zh: '收到 {count} 个订单',
  },
  // Backend error codes of the online orders integration (commands/errors.rs,
  // module `hubrise`).
  err_hubrise_not_connected: {
    fr: "Le serveur Pili refuse la clé de cette caisse : l'installateur doit la remplacer.",
    en: 'The Pili server refuses this till’s key: the installer has to replace it.',
    zh: 'Pili 服务器拒绝了本收银机的密钥：需要安装人员更换。',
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
  err_webshop_cancel_not_possible: {
    fr: "La plateforme n'accepte pas d'annulation d'ici : appelez son support.",
    en: 'The platform takes no cancellation from here: call its support.',
    zh: '平台不接受在此取消：请致电平台客服。',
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
  // Fiscal side of an online order (signed by the FDM).
  webshop_badge_prepaid: { fr: 'Payée', en: 'Paid', zh: '已付款' },
  webshop_badge_unpaid: { fr: 'À encaisser', en: 'To collect', zh: '待收款' },
  webshop_review_title: {
    fr: "À vérifier avant d'accepter",
    en: 'Check before accepting',
    zh: '接受前请核对',
  },
  webshop_action_resync: { fr: 'Vérifier à nouveau', en: 'Check again', zh: '重新核对' },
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
  // A reason followed by what it is about: a product, an option, a charge
  webshop_attention_about: {
    fr: '{reason} : {what}',
    en: '{reason}: {what}',
    zh: '{reason}：{what}',
  },
  webshop_attention_unknown_channel_named: {
    fr: 'Canal inconnu « {what} » : à configurer dans les réglages.',
    en: 'Unknown channel "{what}": set it up in Settings.',
    zh: '未知渠道“{what}”：请在设置中配置。',
  },
  webshop_attention_sold_by_weight_named: {
    fr: 'Produit vendu au poids ({what}) : personne ne le pèse à distance.',
    en: 'Product sold by weight ({what}): nobody weighs it from a distance.',
    zh: '按重量销售的商品（{what}）：无法远程称重。',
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
    fr: 'Quantité non entière ou inférieure à 1.',
    en: 'Quantity not a whole number, or below 1.',
    zh: '数量不是整数或小于 1。',
  },
  webshop_attention_bad_price: {
    fr: 'Prix illisible ou négatif.',
    en: 'Unreadable or negative price.',
    zh: '价格无法识别或为负数。',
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
  // Settings: the channels and how each is signed.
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
  hubrise_health_outbox: {
    fr: '{count} envoi(s) vers le serveur Pili en attente',
    en: '{count} update(s) waiting for the Pili server',
    zh: '{count} 个更新等待发送到 Pili 服务器',
  },
  hubrise_health_parked: {
    fr: '{count} envoi(s) refusé(s) par le serveur Pili',
    en: '{count} update(s) refused by the Pili server',
    zh: '{count} 个更新被 Pili 服务器拒绝',
  },
  // The alarm of the board and the banner under the header of every other staff screen (UX audit O3).
  // No number of minutes: a platform's order is late after 2 minutes, the webshop's after 5.
  online_late_one: {
    fr: '1 commande en ligne attend une réponse depuis trop longtemps',
    en: '1 online order has been waiting too long for an answer',
    zh: '有 1 个线上订单等待回复时间过长',
  },
  online_late_many: {
    fr: '{count} commandes en ligne attendent une réponse depuis trop longtemps',
    en: '{count} online orders have been waiting too long for an answer',
    zh: '有 {count} 个线上订单等待回复时间过长',
  },
  online_late_view: { fr: 'Voir', en: 'View', zh: '查看' },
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
    fr: 'Les commandes en ligne sont désactivées sur cette caisse.',
    en: 'Online orders are switched off on this till.',
    zh: '此收银机已关闭线上订单。',
  },
  err_hubrise_not_configured: {
    fr: 'Les commandes en ligne ne sont pas configurées sur cette caisse : ajoutez la section « pili_api » de pos.json.',
    en: 'Online orders are not set up on this till: add the "pili_api" section of pos.json.',
    zh: '此收银机未配置线上订单：请在 pos.json 中添加 “pili_api” 部分。',
  },
  err_hubrise_unreachable: {
    fr: 'Le serveur des commandes en ligne ne répond pas : la caisse continue sans lui, réessayez plus tard. Détail : {detail}',
    en: 'The online orders server does not answer: the till carries on without it, try again later. Detail: {detail}',
    zh: '线上订单服务器没有响应：收银机照常工作，请稍后重试。详情：{detail}',
  },
  err_hubrise_refused: {
    fr: "Le serveur des commandes en ligne a refusé l'envoi. Détail : {detail}",
    en: 'The online orders server refused what was sent. Detail: {detail}',
    zh: '线上订单服务器拒绝了发送的内容。详情：{detail}',
  },
  err_catalog_sync_refused: {
    fr: 'Le serveur Pili a refusé les modifications du menu : elles attendent une correction, la carte de la caisse reste utilisable. Détail : {detail}',
    en: 'The Pili server refused the menu changes: they wait for a fix, the till’s menu stays usable. Detail: {detail}',
    zh: 'Pili 服务器拒绝了菜单修改：需要修正后再发送，收银机菜单照常可用。详情：{detail}',
  },
  err_catalog_sync_held: {
    fr: 'Synchronisation du menu en pause : le serveur Pili demande d’attendre, elle reprendra d’elle-même. Détail : {detail}',
    en: 'Menu sync paused: the Pili server asks to wait, it will resume by itself. Detail: {detail}',
    zh: '菜单同步已暂停：Pili 服务器要求稍候，稍后会自动继续。详情：{detail}',
  },
  err_catalog_sync_failed: {
    fr: 'La synchronisation du menu a échoué : la carte de la caisse reste utilisable, réessayez plus tard. Détail : {detail}',
    en: 'The menu sync failed: the till’s menu stays usable, try again later. Detail: {detail}',
    zh: '菜单同步失败：收银机菜单照常可用，请稍后重试。详情：{detail}',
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
