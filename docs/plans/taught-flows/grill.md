# Kayıt oturumu ve öğretilen akışlar (Record): tasarım kararları

Özet: Sohi'nin `Record` özelliği, kullanıcının bir iş akışını canlı olarak gösterip (duraklat/sürdür + opsiyonel sesli anlatım, video yok) onu DDD aktivite modeline sahip bir **öğretilen akış**a dönüştürmesini ve tekrar çalıştırmasını sağlar. İlk sürüm Q18–Q23 kapsamının tamamını içerir: mekanik aktiviteleri model çağırmadan yerel doğrulamayla oynatma, karar aktivitelerini dar context ile modele devretme, aktiviteleri yeniden kullanma ve uygun adımları Orca/MCP gibi tool kaynaklarına eşleme. Tüm veriler mevcut SQLite dosyasında ayrı tablolarda (`taught_flows`, `activities`, `recording_sessions`) tutulur; `workflows` tablosu ve korunan seam'ler (`DesktopDriver`, `Interlock`, `guard::judge`, voice `permit`/`schedule`) değiştirilmez. Grill oturumu `20261220-055525`, 2026-12-20. Önceki mimari kararlar: `my-docs/grills/hover-architecture.md` (Q18–Q24).

## Terms
- **event tap**: macOS'ta fare ve klavye olaylarını işletim sistemi düzeyinde dinleyen mekanizma (`CGEventTap`); burada yalnız `ListenOnly` olarak kullanılır. Avoid: keylogger.
- **kayıt oturumu**: Record tuşuyla başlayıp duraklatılabilen, sürdürülüp bitirilince bir öğretilen akışa dönüşen canlı gösterim (`idle` → `recording` ↔ `paused` → `stopped`). Avoid: screen recording, ekran videosu.
- **öğretilen akış**: Bir kullanıcının Sohi'ye göstererek öğrettiği, aktivitelerden oluşan tekrar kullanılabilir iş süreci. Avoid: makro, script, workflow.
- **aktivite**: Öğretilen akışın tek bir uygulama içinde kalan, adı, amacı, girdileri ve çıktıları olan yapı taşı (`mechanical` veya `decision` türünde). Avoid: adım, task.
- **AXValue**: macOS accessibility (erişilebilirlik) ağacında bir metin alanının ya da kontrolün o anki değeri. Avoid: ham metin.
- **STT**: Speech-to-text; konuşma sesini zaman damgalı metne çeviren adım. Avoid: ses kaydı.

## Why
Arif'in ihtiyacı: "mevcut devam eden sohi-orchestration session'ı ile paralelde … mesela record özelliği bana çok lazım." Kullanıcı farklı uygulamalardaki (ör. Gmail → Orca) tekrar eden iş akışlarını göstererek ve anlatarak öğretmek, sonra uygulama değişene kadar hızlı ve güvenli biçimde tekrar çalıştırmak istiyor. Memory Router (`docs/plans/memory-router/`) paralel oturumda ilerlediği için çalışma ayrı worktree/branch'te ve hafıza dosyalarına dokunmadan yürütülür.

## Locked decisions

### q1: İlk çalışan Record sürümü (v1) kapsamı
**C: Tam Q18–Q23 tek seferde: mekanik oynatma + karar aktivitelerini modele devretme + aktivite yeniden kullanımı + CLI/MCP tool eşlemesi.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| A: Kayıt + aktivitelere bölme + yalnız mekanik aktiviteleri yerel doğrulamayla oynatma | mixed | good | good | good |
| B: Yalnız kayıt + olay/anlatım saklama + planner'a ipucu olarak verme | poor | good | good | good |
| **C: Tam Q18–Q23 tek seferde: mekanik oynatma + karar aktivitelerini modele devretme + aktivite yeniden kullanımı + CLI/MCP tool eşlemesi** | **good** | **mixed** | **poor** | **mixed** |

Reddedilenler: A, karar gerektiren adımlarda v1'i durdurduğu için UX açısından yarım kalıyordu (öneri A idi; Arif C'yi seçti). B otomatik oynatma vermediği için hız hedefini karşılamıyordu. C'nin en zayıf ekseni `risk` (kırılma ve merge çakışması riski yüksek); bunu azaltmak için kod ayrı worktree'de dilimler halinde geliştirilecek, `memory*`/`decision.rs` dosyalarına dokunulmayacak ve `shell.rs`/`tools.rs`/`engine.rs` bağlantıları en küçük yüzeyde tutulacak.

### q2: Kayıt sırasında yazılan metin ve kısayollar
**A: Odaklanılan alanın `AXValue` (accessibility değeri) özetini işlem bitiminde al, `Redactor` secret taramasından geçir; kısayolları (Cmd/Ctrl) ayrı olay olarak kaydet.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A: `AXValue` özeti + `Redactor` + ayrı kısayol olayı** | **good** | **good** | **mixed** | **good** |
| B: Yazılan metni hiç saklama; yalnız kontrol rolü, adı ve "metin girildi" işareti | mixed | mixed | good | good |
| C: Tüm ham tuş vuruşlarını zaman damgasıyla sakla | mixed | poor | poor | mixed |

Parola alanları ve gizli tarayıcı pencereleri (`browserWindowIsPrivate`) her koşulda atlanır. Reddedilenler: B gerçek örnek değeri kaybettiği için alan eşlemesini zorlaştırıyor; C silme/IME gürültüsü ve yüksek gizlilik riski üretiyor. A'nın en zayıf ekseni `risk`: kişisel/müşteri metinleri yerel DB'ye ve aktivite bölme çağrısına girebilir (kullanıcı onay ekranında bunları değişken parametreye çevirir).

### q3: Sesli anlatım (Q22)
**B: Anlatım opsiyonel olsun (mikrofon anahtarı): açıksa zaman damgalı STT transkripti alınır, kapalıysa yalnız olaylar ve kayıt sonu kısa yazılı özet kullanılır.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| A: Anlatım her kayıtta açık, yalnız transkript tutulur | mixed | good | good | mixed |
| **B: Anlatım opsiyonel (mikrofon anahtarı); açıksa transkript, kapalıysa olay + kayıt sonu özet** | **good** | **mixed** | **good** | **good** |
| C: Kayıt boyunca ham ses tut, `Stop` sonrası çok modlu modele gönder | good | good | mixed | poor |

Voice seam'indeki `permit`/`schedule` çekirdeğine dokunulmaz (`AGENTS.md`); ham ses diske yazılmaz. Reddedilenler: A sessiz ortamda/toplantıda kayıt almayı zorlaştırır; C büyük ses dosyaları ve yüksek token/gecikme maliyeti yaratır. B'nin en zayıf ekseni `correct`: mikrofon kapalıyken hangi alanın değişken olduğu çıkarımı zayıflar ve onay kartında kullanıcı düzeltmesi gerektirir.

### q5: Aktiviteler arası veri aktarımı ve CLI/MCP tool eşlemesi
**A: Yapılandırılmış `inputs`/`outputs` sözleşmesi + kayıt sonu onay ekranı: Sohi aktivite türünü (`mechanical`/`decision`), değişkenleri ve CLI/MCP tool önerisini çıkarır; kullanıcı tek kartta onaylayıp/düzeltir.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A: Yapılandırılmış `inputs`/`outputs` + kayıt sonu onay kartı** | **mixed** | **good** | **good** | **good** |
| B: Serbest metin özet aktarımı; tool seçimi çalıştırma anında modele bırakılır | good | mixed | mixed | poor |
| C: Onay sormadan otomatik kayıt ve hemen çalıştırma | good | poor | poor | good |

`Explore deeper` değerlendirmesiyle birlikte seçildi: `sources.rs` zaten düz JSON schema doğrulaması, `Approve` onay kartı ve `TEXT_CAP`/`RESULT_CAP` temizliği uyguluyor. Reddedilenler: B her replay'de model token'ı/gecikmesi harcar ve aktiviteler arası sözleşme kırılır; C yanlış `mechanical` veya yanlış tool eşlemesini kontrolsüz çalıştırır. A'nın en zayıf ekseni `ux`: her kayıt bitiminde kısa bir onay tıklaması gerekir.

### q6: Depolama ve mevcut `workflows` tablosuyla ilişki
**A: Aynı SQLite dosyasında yeni ve ayrı tablolar (`taught_flows`, `activities`, `recording_sessions`); mevcut `workflows` tablosu ve `workflow.rs` bozulmadan kalır.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A: Aynı SQLite'ta ayrı tablolar; `workflows` korunur** | **mixed** | **good** | **good** | **good** |
| B: Mevcut `workflows` `payload` alanını genişlet | good | mixed | poor | good |
| C: Ayrı SQLite dosyası (`taught_flows.sqlite`) veya düz JSON klasörü | mixed | mixed | mixed | mixed |

Reddedilenler: B eski şemayı ve upstream `workflow.rs` cherry-pick uyumunu bozar; C atomik işlem ve tek yedekleme avantajını kaybettirir. A'nın en zayıf ekseni `ux`: Memory ekranında `Saved workflows` ve `Taught flows` iki ayrı bölüm olarak görünür.

### q7: Aktivite bölme ve karar aktivitelerinde model seçimi
**A: Mevcut seçili execution provider'ı (`providers::execution::of`) kullan; aktivite bölme tek yapılandırılmış JSON çağrısı olsun, `decision` aktivitesi yalnız kendi amacı, örneği ve tanımlı tool'larıyla çalışsın.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A: Seçili execution provider; dar context ile `decision` çağrısı** | **good** | **good** | **good** | **mixed** |
| B: Ayrı ucuz/hızlı model ayarı (`Prefs` migration gerekir) | mixed | good | mixed | good |
| C: Bölmede yalnız yerel kural; model yalnız `decision` sırasında | mixed | poor | good | good |

Reddedilenler: B `Prefs` (`deny_unknown_fields`) migration riski getirir; C aynı uygulama içindeki mantıklı bölünmeleri, `inputs`/`outputs` ve tool eşlemesini çıkaramaz. A'nın en zayıf ekseni `cost`: ana model pahalıysa bölme ve karar adımları da onu kullanır.

### q8: Mekanik doğrulama, eskime (`stale`) ve güvenlik sınırı
**A: Kontrolü `AXRole` + `AXTitle`/`AXIdentifier` + pencere bağlamıyla ara (koordinat yalnız son ipucu, tek başına asla tıklanmaz); yoksa veya `Interlock` tetiklenirse anında dur, yalnız o aktiviteyi `stale` işaretle ve kullanıcı onaylarsa normal planlamaya devret; `irreversible` adımlar onay kartı ister.**

| Option | UX | Correct | Risk | Cost |
|---|---|---|---|---|
| **A: Accessibility kimliğiyle ara; yoksa/`Interlock`'ta dur, aktiviteyi `stale` işaretle, onayla devret** | **mixed** | **good** | **good** | **good** |
| B: Ad bulunamazsa bir kez koordinata tıkla | good | mixed | poor | good |
| C: Sormadan normal planner'a devret ve eski kaydın üzerine yaz | good | poor | poor | mixed |

Reddedilenler: B ve C geri alınamaz yanlış tıklama riski taşır. A'nın en zayıf ekseni `ux`: küçük bir etiket değişiminde oynatma durur ve kullanıcıdan onay veya yeniden öğretme ister.

## Routine choices
- **q4 kayıt kontrolleri**: Sürüklenebilir küçük yüzen kontrol çubuğu (`● REC`, süre, `Pause/Resume`, `Mic`, `Stop`) + global kısayol; başlatma/kütüphane Memory ekranında (`A`).
- **q9 başlatma yolu**: Hem Memory ekranında `Run` düğmesi (gerekli `inputs` için küçük form) hem sohbet/sesli komuttan `run_taught_flow` tool'uyla başlatma; düşük eşleşme veya `irreversible` adımda onay kartı (`A`).

## Verified facts
- `src-rust/native/desktop.m` içinde listen-only `CGEventTapCreate` (`rd_listen`, satır 1664–1724), `AXUIElementCopyElementAtPosition` (satır 1822) ve `browserWindowIsPrivate` (satır 508) zaten mevcut.
- `src-rust/src/store.rs` içinde `workflows(name, payload)` ve `workflow_repetitions(signature, runs)` tabloları var (satır 172–173).
- `src-rust/src/workflow.rs` düz `WorkflowStep` listesi (`tool`, `operation`, `check`) ve `WorkflowHint` içeriyor.
- `src-rust/src/sources.rs` düz JSON schema doğrulaması, `Approve` onay kartı (`irreversible`), `TEXT_CAP = 1200` ve `RESULT_CAP = 8000` sınırlarını uyguluyor.
- `src-rust/src/providers/execution.rs` `of` ile seçili execution provider seam'ini sağlıyor.
- `public/layout.js` Memory ekranını ve `Saved workflows` bölümünü barındırıyor (satır 340–344).
- `src-rust/src/memory*`, `decision.rs` ve `docs/knowledge/architecture/memory-sources.md` aktif Memory Router oturumunun sınırında; bu özellik ayrı worktree/branch'te geliştirilir.

## Risks
- `q1=C` geniş kapsamı nedeniyle dilimli (tracer-bullet) ilerleme şart; aksi halde `shell.rs`, `tools.rs` ve `engine.rs` tarafında paralel Memory Router oturumuyla merge çakışması büyür.
- `q2=A` nedeniyle müşteri veya kişisel metinler `AXValue` üzerinden yerel DB'ye ve aktivite bölme model çağrısına girebilir (`Redactor` secret'ları yakalar ama PII için kullanıcı onay ekranında değişkenleştirme gerekir).
- `q5=A` ve `q8=A`'da yanlış sınıflandırılan bir `mechanical` aktivite veya `irreversible: false` tool çağrısı istenmeyen yan etki üretebilir.
- `q3=B` için STT entegrasyonu voice `permit`/`schedule` çekirdeğine dokunmadan ayrı bağlanmalıdır.
- macOS'ta gerçek uygulama izinleri (Accessibility / Input Monitoring) çalışırken canlı test gerektirir.

## Deferred
- Tenant/admin 3 katmanlı akış paylaşımı ve sürüm senkronu (Q19 admin katmanı): admin sistemi gelince açılır.
- Aktivite bölme ve karar aktiviteleri için ayrı ucuz/hızlı model ayarı (`Prefs` migration): maliyet ölçümü gerekirse açılır.
- Videodan öğrenme (Q24): canlı kayıt çalıştıktan sonra açılır.
- Windows masaüstü olay yakalama adapter'ı: ilk Windows tenant'ı belli olunca açılır.

## Open threads
None.
