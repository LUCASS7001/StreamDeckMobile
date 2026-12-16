import { deck } from "./connection";

const en = {
  connected: "Connected",
  connecting: "Connecting",
  reconnecting: "Reconnecting",
  offline: "Offline",
  ms: "ms",
  pairTitle: "Approve this phone on your PC",
  pairBody: "A pairing request is waiting in the Stream Deck Mobile window on your PC. Approve it once and this phone stays trusted.",
  pairDevice: "This phone",
  deniedTitle: "This phone was declined",
  deniedBody: "Someone pressed Deny on the PC, or this phone was removed from the trusted list.",
  tryAgain: "Ask again",
  firstTitle: "Finding your PC",
  firstBody: "Make sure the PC app is running and both devices are on Tailscale.",
  emptyTitle: "No keys here yet",
  emptyBody: "Add keys to this mode in the Stream Deck Mobile app on your PC. They appear here instantly.",
  rotate: "Turn your phone sideways",
  install: "Install for fullscreen",
  installBody: "Add to your home screen: no browser bar, always landscape.",
  installCta: "Install",
  later: "Later",
  failed: "Didn't work",
  updateTitle: "Update needed",
  modes: "Modes",
  back: "Back",
  autoSwitched: "Switched to {mode}",
  holding: "Holding",
  holdForMore: "Hold for more controls",
};

type Strings = typeof en;

const ar: Strings = {
  connected: "متصل",
  connecting: "جارٍ الاتصال",
  reconnecting: "إعادة الاتصال",
  offline: "غير متصل",
  ms: "مللي ث",
  pairTitle: "وافق على هذا الهاتف من الكمبيوتر",
  pairBody: "هناك طلب اقتران بانتظارك في نافذة Stream Deck Mobile على الكمبيوتر. وافق مرة واحدة وسيبقى هذا الهاتف موثوقًا.",
  pairDevice: "هذا الهاتف",
  deniedTitle: "تم رفض هذا الهاتف",
  deniedBody: "ضغط أحدهم على رفض في الكمبيوتر، أو أُزيل هذا الهاتف من قائمة الأجهزة الموثوقة.",
  tryAgain: "اطلب مرة أخرى",
  firstTitle: "جارٍ البحث عن الكمبيوتر",
  firstBody: "تأكد أن تطبيق الكمبيوتر يعمل وأن الجهازين متصلان بـ Tailscale.",
  emptyTitle: "لا توجد أزرار هنا بعد",
  emptyBody: "أضف أزرارًا لهذا الوضع من تطبيق Stream Deck Mobile على الكمبيوتر، وستظهر هنا فورًا.",
  rotate: "أدر هاتفك أفقيًا",
  install: "ثبّت التطبيق لملء الشاشة",
  installBody: "أضفه إلى الشاشة الرئيسية: بدون شريط المتصفح، وبالوضع الأفقي دائمًا.",
  installCta: "تثبيت",
  later: "لاحقًا",
  failed: "لم ينجح",
  updateTitle: "يلزم التحديث",
  modes: "الأوضاع",
  back: "رجوع",
  autoSwitched: "تم التبديل إلى {mode}",
  holding: "مضغوط",
  holdForMore: "اضغط مطولاً لمزيد من التحكم",
};

/** Arabic when the PC says so, or when the PC says "auto" and the phone is in Arabic. */
export const isArabic = (): boolean =>
  deck.lang === "ar" || (deck.lang !== "en" && navigator.language.toLowerCase().startsWith("ar"));

export const t = (): Strings => (isArabic() ? ar : en);
