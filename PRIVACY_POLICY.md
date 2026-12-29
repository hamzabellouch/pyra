Privacy Policy - Pyra
Last Updated: December 29, 2026


1. Executive Summary & Overview

Pyra is an open-source, cross-platform desktop capsule application (Dynamic Island-style) built with Rust and Tauri v2 for Windows, Linux, and macOS. It provides quick shortcuts, a drag-and-drop file shelf, live media controls with real-time audio visualization, a countdown timer, and handy desktop tools (screenshot, color picker, and OCR). Core Privacy Commitment > Pyra operates "100% locally on your device". We do not collect, store, transmit, share, or sell any personal data, shortcuts, file lists, screen captures, audio streams, OCR results, or device identifiers to external servers, analytics providers, or third parties.


2. Information Processed On-Device
To deliver its core desktop utility features, Pyra reads and processes the following information "locally on your device":

- Quick-Link Shortcuts & Preferences: Your saved website URLs, local application/folder paths, arguments, working directories, language, theme, capsule layout, opacity, and monitor selection are stored locally in `config.json`.
- File Shelf References: Paths of files you drag onto the shelf are stored locally in `shelf.json`. Pyra only stores references to your files and never copies or uploads the original files.
- Icon & Thumbnail Cache: Extracted app icons and shelf item thumbnails are stored locally as hashed image files inside `cache/` to keep JSON files small and fast.
- Real-Time Audio Levels (Windows): When visible and media is playing, Pyra reads speaker output via Windows WASAPI Loopback solely in memory to drive the four equalizer bars. Audio samples are never recorded, saved to disk, or transmitted anywhere.
- Screen Captures, Color Picks & OCR: Screenshots, picked `#HEX` colors, and OCR-extracted text are processed strictly locally on your device and copied to your system clipboard only when you invoke those tools.
- Local Storage Locations:
  - Windows: `%APPDATA%\com.pyra.app` (`config.json`, `shelf.json`, `cache/`) and `%LOCALAPPDATA%\com.pyra.app` (WebView2 runtime data).
  - macOS: `~/Library/Application Support/com.pyra.app` (or next to the executable when writable).
  - Linux: `$XDG_CONFIG_HOME/pyra` or `~/.config/pyra` (or next to the executable when writable).


3. System Capabilities & Their Purposes
Pyra accesses specific operating system capabilities strictly to deliver its core desktop functionality:

A. Media Session & Audio Loopback (`SMTC` / `WASAPI` / `MPRIS` / `AppleScript`)
- Purpose: Displays active track metadata and album art, provides playback/seek controls, and animates the 4-bar audio equalizer in sync with real-time loudness on Windows.
- Scope: Active only when media display is enabled; audio loopback is stopped and released completely when hidden, tucked in `Peek`, or paused.

B. Screen Capture, Color Picker & Local OCR (`ms-screenclip:`, GDI, Windows OCR)
- Purpose: Lets you take screenshots, pick a `#HEX` pixel color from the screen, and extract text from an image using built-in local OCR.
- Scope: Triggered exclusively when you manually click the corresponding tool button.

C. Local File System & Clipboard Access
- Purpose: Reads shortcut icons/arguments, generates compact shelf thumbnails, saves `config.json`/`shelf.json`/`cache/`, and copies picked colors, OCR text, or shelf files to the clipboard.
- Scope: Used strictly for items you add or actions you trigger.

D. Global Keyboard Shortcuts & Window Overlay
- Purpose: Enables `Alt + Space` (expand/collapse) and `Ctrl + Alt + M` (hide/show), keeps the capsule positioned at the top edge of your selected monitor, and optionally auto-hides during fullscreen apps.
- Scope: Active only while Pyra is running.

E. Optional Autostart Registration
- Purpose: Allows Pyra to launch automatically when you sign in to your desktop if you enable the toggle in Settings.
- Scope: Disabled or enabled strictly by the user.

F. User-Initiated Network Access (Update Checker)
- Purpose: Checks whether a newer release is available on GitHub Releases when you manually click "Check for Update".
- Scope: Connects only to `https://api.github.com/repos/hamzabellouch/pyra/releases/latest` using the OS built-in `curl` (or `wget` fallback on Unix). No personal data or usage telemetry is sent.


4. Third-Party Components & Local Processing Disclosure
Pyra relies on open-source libraries and native OS APIs (including Rust, Tauri v2, WebView2 on Windows, WebKitGTK on Linux, WebKit on macOS, and built-in OS media/OCR frameworks):

- Local Execution Only: All UI rendering, media controls, audio metering, thumbnails, and OCR execute locally on your computer.
- Zero External Telemetry: Pyra does not include external analytics SDKs, crash-reporting servers, or telemetry frameworks.
- User Control: Users can open the config folder, edit or remove shortcuts, clear the shelf, reset settings, or disable media display and autostart at any time.


5. Content Rights & Copyright Responsibility
Pyra is a desktop utility tool for organizing shortcuts, controlling media playback, managing temporary shelf references, and running local tools.

- User Responsibility: Users are solely responsible for the files, URLs, screenshots, and media they access or process on their devices.
- No Hosted Content: Pyra does not host, upload, re-transmit, or index any user files or third-party media.


6. Children's Privacy Notice
Pyra is not directed to children under the age of 13 (or 16 in certain jurisdictions). Because Pyra operates 100% locally and does not collect or transmit any personal data, we do not knowingly solicit or collect personal information from children.


7. Data Sharing, Analytics & Advertising

- No External Data Sharing: No shortcuts, file paths, screenshots, OCR text, audio data, or personal information leave your device.
- No Third-Party Analytics / Tracking: Pyra does not integrate third-party tracking SDKs, behavioral analytics, or telemetry frameworks.
- No Ads: Pyra is 100% clean and does not display targeted or third-party advertisements.


8. Data Retention & Lifecycle

- In-Memory Audio & Transient Buffers: Audio samples used for the equalizer bars are processed immediately in memory and discarded after computing the 4 level values. Unused cached icons/thumbnails are automatically garbage-collected from `cache/`.
- Deletion & Uninstallation:
  - Deleting the standalone `Pyra` portable executable does **not** automatically remove your saved data folder (so updates preserve your settings). To remove all local data permanently, delete `%APPDATA%\com.pyra.app` and `%LOCALAPPDATA%\com.pyra.app` on Windows (`~/Library/Application Support/com.pyra.app` on macOS, or `~/.config/pyra` on Linux).
  - Uninstalling the installed build removes the application files; any remaining user config folder can be removed manually if you wish to erase all preferences.


9. Managing Controls & User Rights
You maintain full control over Pyra's features and local data at all times:

1. Toggle media display, fullscreen auto-hide, taskbar color matching, hover glow, and autostart directly in `Settings`.
2. Open or erase your local data directory (`config.json`, `shelf.json`, `cache/`) at any time via the `Open folder` action in Settings or the system tray menu.


10. Changes to This Privacy Policy
We may update our Privacy Policy from time to time to reflect app updates or regulatory requirements. Any changes will be posted within this document with an updated "Last Updated" date.


11. Contact & Support
If you have any questions or feedback regarding this Privacy Policy or system access usage, please contact us at:  
Email: hamzabellouchcontact@gmail.com


---


سياسة الخصوصية - Pyra
آخر تحديث: ٢٩ ديسمبر ٢٠٢٦

١. الملخص التنفيذي والنظرة العامة

Pyra هو تطبيق سطح مكتب مفتوح المصدر ومتعدد المنصات (بأسلوب Dynamic Island) مبني بلغة Rust وإطار Tauri v2 لأنظمة Windows وLinux وmacOS. يوفّر اختصارات سريعة، ورفّ ملفات بالسحب والإفلات، وتحكّمًا مباشرًا بالوسائط مع مؤثرات صوتية حيّة، ومؤقّتًا تنازليًا، وأدوات سطح مكتب (لقطة شاشة، سحب لون، واستخراج نص OCR). الالتزام الأساسي بالخصوصية > يعمل Pyra بنسبة "١٠٠٪ محليًا على جهازك". نحن لا نجمع أو نخزن أو ننقل أو نشارك أو نبيع أي بيانات شخصية، أو اختصارات، أو قوائم ملفات، أو لقطات شاشة، أو مقاطع صوتية، أو نصوص OCR، أو معرّفات جهاز إلى خوادم خارجية، أو مزودي التحليلات، أو أطراف ثالثة.

٢. المعلومات التي تتم معالجتها على الجهاز
لتقديم ميزاته الأساسية على سطح المكتب، يقوم Pyra بقراءة ومعالجة المعلومات التالية "محليًا على جهازك":

* الاختصارات والتفضيلات المحلية: تُحفظ روابط المواقع، ومسارات التطبيقات والمجلدات، والوسائط البرمجية (`args`)، ومجلد العمل، واللغة، والمظهر، وأبعاد الكبسولة، والشفافية، والشاشة المختارة محليًا في ملف `config.json`.
* مراجع رفّ الملفات (`Shelf`): تُحفظ مسارات الملفات التي تسحبها إلى الرفّ محليًا في ملف `shelf.json`. يحفظ Pyra مراجع المسارات فقط ولا ينسخ أو يرفع الملفات الأصلية.
* ذاكرة الأيقونات والمصغّرات (`cache/`): تُحفظ أيقونات الاختصارات والصور المصغّرة لعناصر الرفّ محليًا كملفات صور صغيرة داخل مجلد `cache/` لتقليل حجم ملفات JSON وتحسين الأداء.
* مستويات الصوت الحيّة (Windows): عندما تكون الكبسولة مرئية والصوت يعمل، يقرأ Pyra خرج الصوت عبر WASAPI Loopback في الذاكرة فقط لتحريك الأشرطة الأربعة. لا يتم تسجيل الصوت أو حفظه على القرص أو إرساله أبدًا.
* لقطات الشاشة وسحب الألوان واستخراج النص (`OCR`): تُعالج جميعها محليًا بالكامل على جهازك وتُنسخ إلى الحافظة فقط عند استخدامك لتلك الأدوات.
* أماكن التخزين المحلية:
  * Windows: `%APPDATA%\com.pyra.app` (`config.json` و`shelf.json` و`cache/`) و`%LOCALAPPDATA%\com.pyra.app` (بيانات تشغيل WebView2).
  * macOS: `~/Library/Application Support/com.pyra.app` (أو بجانب الملف التنفيذي إذا كان قابلًا للكتابة).
  * Linux: `$XDG_CONFIG_HOME/pyra` أو `~/.config/pyra` (أو بجانب الملف التنفيذي إذا كان قابلًا للكتابة).

٣. قدرات النظام المستخدمة وأغراضها
يستخدم Pyra قدرات نظام التشغيل المحددة فقط لتقديم وظائفه الأساسية على سطح المكتب:

أ. جلسات الوسائط وقراءة مستوى الصوت (`SMTC` / `WASAPI` / `MPRIS` / `AppleScript`)

* الغرض: عرض معلومات المقطع وصورة الغلاف، وتوفير أزرار التحكم وشريط التقديم، وتحريك أشرطة الصوت الأربعة بالتزامن الحقيقي مع ارتفاع وانخفاض الصوت على Windows.
* النطاق: يعمل فقط عند تفعيل شريط الوسائط؛ ويُوقف التقاط الصوت ويُحرَّر تمامًا عند الإخفاء أو وضع `Peek` أو الإيقاف المؤقت.

ب. لقطة الشاشة وسحب اللون و`OCR` المحلي (`ms-screenclip:`، GDI، Windows OCR)

* الغرض: التقاط لقطة شاشة، سحب كود لون `#HEX` من الشاشة، واستخراج النص من صورة محليًا.
* النطاق: يُشغَّل حصريًا عند نقرك يدويًا على زر الأداة.

ج. الوصول المحلي للملفات والحافظة

* الغرض: قراءة أيقونات الاختصارات، إنشاء مصغّرات الرفّ، حفظ `config.json`/`shelf.json`/`cache/`، ونسخ الألوان والنصوص والملفات للحافظة.
* النطاق: يقتصر فقط على العناصر والإجراءات التي يبدؤها المستخدم.

د. اختصارات لوحة المفاتيح العامة ونافذة الكبسولة العلوية

* الغرض: تفعيل `Alt + Space` (تمديد/تقليص) و`Ctrl + Alt + M` (إخفاء/إظهار)، وتثبيت الكبسولة أعلى الشاشة المختارة مع إخفاء تلقائي اختياري في وضع ملء الشاشة.
* النطاق: نشط فقط أثناء تشغيل Pyra.

هـ. التشغيل التلقائي الاختياري مع النظام

* الغرض: تشغيل Pyra تلقائيًا عند تسجيل الدخول إلى سطح المكتب إذا فعّل المستخدم الخيار من الإعدادات.
* النطاق: يُفعَّل ويُعطَّل بالكامل بقرار المستخدم.

و. الاتصال بالشبكة بطلب المستخدم فقط (فحص التحديثات)

* الغرض: التحقق مما إذا كان هناك إصدار أحدث على GitHub Releases عند نقرك يدويًا على زر "التحقق من التحديث".
* النطاق: يتصل فقط بالرابط `https://api.github.com/repos/hamzabellouch/pyra/releases/latest` باستخدام أداة `curl` المدمجة في النظام (أو `wget` كبديل على أنظمة Unix)، دون إرسال أي بيانات شخصية أو قياسات استخدام.

٤. الإفصاح عن المكوّنات مفتوحة المصدر والمعالجة المحلية
يعتمد Pyra على مكتبات مفتوحة المصدر وواجهات النظام الأصلية (بما في ذلك Rust وTauri v2 وWebView2 على Windows وWebKitGTK على Linux وWebKit على macOS وواجهات الوسائط وOCR المدمجة في النظام):

* التنفيذ المحلي فقط: جميع عمليات عرض الواجهة والتحكم بالوسائط وقياس الصوت والمصغّرات وOCR تُنفَّذ محليًا على حاسوبك.
* عدم وجود قياس عن بُعد خارجي: لا يتضمن Pyra أي SDKs للتحليلات أو تقارير الأعطال أو التتبع.
* تحكم المستخدم: يمكن للمستخدم فتح مجلد الإعدادات، تعديل أو حذف الاختصارات، تفريغ الرفّ، إعادة ضبط الإعدادات، أو تعطيل الوسائط والتشغيل التلقائي في أي وقت.

٥. حقوق المحتوى ومسؤولية حقوق النشر
Pyra هو أداة مساعدة لسطح المكتب لتنظيم الاختصارات والتحكم بالوسائط وإدارة مراجع الملفات المؤقتة وتشغيل الأدوات المحلية.

* مسؤولية المستخدم: يتحمل المستخدمون وحدهم المسؤولية عن الملفات والروابط والصور والوسائط التي يصلون إليها أو يعالجونها على أجهزتهم.
* عدم استضافة المحتوى: لا يقوم Pyra باستضافة أو رفع أو إعادة نقل أو فهرسة أي ملفات مستخدمين أو وسائط خارجية.

٦. إشعار خصوصية الأطفال
Pyra غير موجه للأطفال دون سن ١٣ عامًا (أو ١٦ عامًا في بعض الولايات القضائية). ونظرًا لأن Pyra يعمل بنسبة ١٠٠٪ محليًا ولا يجمع أو ينقل أي بيانات شخصية، فإننا لا نطلب أو نجمع عن علم أي معلومات شخصية من الأطفال.

٧. مشاركة البيانات والتحليلات والإعلانات

* عدم مشاركة البيانات خارجيًا: لا تغادر أي اختصارات أو مسارات ملفات أو لقطات شاشة أو نصوص OCR أو بيانات صوتية أو معلومات شخصية جهازك.
* عدم وجود تحليلات أو تتبع من جهات خارجية: لا يدمج Pyra أي SDKs للتتبع من جهات خارجية، أو تحليلات سلوكية، أو أطر عمل للقياس عن بُعد.
* لا توجد إعلانات: Pyra نظيف بنسبة ١٠٠٪ ولا يعرض إعلانات موجهة أو إعلانات من جهات خارجية.

٨. الاحتفاظ بالبيانات ودورة حياتها

* البيانات الصوتية والمخازن المؤقتة: تُعالَج عينات الصوت الخاصة بالأشرطة الأربعة فورًا في الذاكرة وتُهمل مباشرة بعد حساب القيم. كما تُحذف الأيقونات والمصغّرات غير المستخدمة تلقائيًا من `cache/`.
* الحذف وإلغاء التثبيت:
  * حذف ملف `Pyra` المحمول (`portable`) وحده **لا يحذف** مجلد البيانات المحفوظ تلقائيًا (حتى تبقى إعداداتك عند التحديث). لمسح جميع البيانات المحلية نهائيًا، احذف `%APPDATA%\com.pyra.app` و`%LOCALAPPDATA%\com.pyra.app` على Windows (`~/Library/Application Support/com.pyra.app` على macOS، أو `~/.config/pyra` على Linux).
  * إلغاء تثبيت النسخة المثبّتة يزيل ملفات التطبيق؛ ويمكن حذف مجلد بيانات المستخدم يدويًا إذا رغبت في مسح كل التفضيلات.

٩. إدارة الخيارات وحقوق المستخدم
تحتفظ بالتحكم الكامل في ميزات Pyra وبياناته المحلية في جميع الأوقات:

1. تفعيل أو تعطيل الوسائط، والإخفاء التلقائي بوضع ملء الشاشة، ومطابقة لون شريط المهام، والتوهج عند التمرير، والتشغيل التلقائي مباشرة من `الإعدادات`.
2. فتح أو حذف مجلد البيانات المحلي (`config.json` و`shelf.json` و`cache/`) في أي وقت عبر خيار `مجلد البرنامج` في الإعدادات أو من قائمة أيقونة شريط النظام (System Tray).

١٠. التغييرات على سياسة الخصوصية هذه
قد نقوم بتحديث سياسة الخصوصية الخاصة بنا من وقت لآخر لتعكس تحديثات التطبيق أو المتطلبات التنظيمية. سيتم نشر أي تغييرات داخل هذا المستند مع تحديث تاريخ "آخر تحديث".

١١. التواصل والدعم
إذا كانت لديك أي أسئلة أو ملاحظات بشأن سياسة الخصوصية هذه أو استخدام صلاحيات النظام، فيرجى التواصل معنا على:

البريد الإلكتروني: [hamzabellouchcontact@gmail.com](mailto:hamzabellouchcontact@gmail.com)
