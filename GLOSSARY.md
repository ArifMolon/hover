# Glossary

Domain language for Sohi. Architecture vocabulary (module, interface, seam, adapter, depth, leverage, locality) follows the deep-module definitions; do not substitute component, service, API or boundary.

**deepening**: Shallow (interface'i neredeyse implementasyonu kadar karmaşık) bir modülü, küçük interface arkasında çok davranış taşıyan deep modüle çeviren refactor. _Avoid_: temizlik, rewrite.

**seam**: Davranışın o yeri düzenlemeden değiştirilebildiği nokta; modülün interface'inin durduğu yer. _Avoid_: boundary, katman.

**adapter**: Bir seam'deki interface'i karşılayan somut şey (ör. macOS için DesktopDriver). _Avoid_: wrapper.

**upstream**: Fork'un geldiği asıl repo: promptadvisers/hover (Mark Kashef). _Avoid_: orijinal, ana repo.

**hard fork**: Upstream'den artık merge almayan, kendi yoluna giden fork.

**tool kaynağı**: Hover'ın tool kataloğuna dışarıdan tool ekleyen şey; her dış uygulama (Orca, OMP…) bir adapter ile bağlanır. _Avoid_: plugin, entegrasyon.

**MCP client**: Başka bir uygulamanın MCP server'ına bağlanıp onun tool'larını çağıran taraf. Sohi hem MCP server hem client: kullanıcının `mcp-servers.json` dosyasında listelediği stdio server'lar birer tool kaynağı olur.

**hafıza kaynağı**: Hover'ın okuduğu ya da yazdığı bir bilgi deposu: Honcho, bir projenin OKF bundle'ı, Obsidian vault'u ya da Hover'ın kendi yerel deposu. _Avoid_: memory backend.

**müşteri paketi**: Bir tenant'a özel, build zamanında uygulamaya giren tanım: marka, tenant kimliği ve admin adresi. _Avoid_: profil, tema.

**hafıza router'ı**: Bir bilginin hangi hafıza kaynağına yazılacağına ve bir soru için hangi kaynaklara bakılacağına karar veren adım. _Avoid_: memory manager.

**bağlı klasör**: Hover'ın altında OKF bundle'ı ve Obsidian vault'u aradığı klasör (ör. `~/Projects`); liste veri klasöründeki `memory-sources.json`'dadır. _Avoid_: mount.

**proje bilgisi**: Bağlı klasörlerde bulunan OKF bundle'larından okunan, salt okunur hafıza kaynağı (`knowledge`): projelerin kararları, kuralları ve durumu. _Avoid_: docs search.

**Obsidian notları**: Bağlı klasörlerde bulunan Obsidian vault'larından diskten okunan, salt okunur hafıza kaynağı (`notes`): kullanıcının kişisel notları, araştırmaları ve taslakları. _Avoid_: ikinci beyin, wiki.
**Honcho**: Kullanıcının diğer asistanlarının (ör. Claude Code oturumları) onun hakkında öğrendiklerini tutan sunucu; Sohi onu salt okunur bir hafıza kaynağı (`honcho`) olarak okur: tercihler, alışkanlıklar, kişiler, süren işler. Peer card'ından çıkan kısa **profil özeti** ses talimatlarının sonuna veri olarak eklenir. _Avoid_: user memory.

**Sohi**: Ürünün adı; Semroi şirketinin AI agent'ı. Hover, kodun geldiği upstream projenin adı olarak kalır. _Avoid_: Hover (ürün için).

**tenant**: Sohi'nin kendisine özel kurulduğu bir müşteri kuruluş (ör. Myra Dental) ya da Semroi'nin kendisi. _Avoid_: müşteri hesabı.

**admin**: Semroi'nin tenant'ları ve onların bağlandığı servisleri (veri, RAG, tool kaynakları) yönettiği merkezi sistem. _Avoid_: panel, backoffice.

**öğretilen akış**: Bir kullanıcının ya da Semroi'nin Sohi'ye göstererek öğrettiği, bir tenant'ın kendi uygulamasındaki iş adımları dizisi. _Avoid_: makro, script, workflow (Hover'ın mevcut özelliği için ayrı).

**aktivite**: Öğretilen akışın tek bir uygulama içinde kalan, adı ve amacı olan parçası (ör. "Gmail: X kişisinden gelen mailleri oku"). _Avoid_: adım (tek tıklama için ayrı), task.

**kayıt oturumu**: Record tuşuyla başlayan, duraklatılıp sürdürülebilen ve bitince bir öğretilen akışa dönüşen gösterim. _Avoid_: screen recording (video kastedilmiyorsa).

**mekanik aktivite**: Model çağırmadan, kaydedilen kontrolleri accessibility rolü ve başlığıyla bulup tekrar oynatılan aktivite. _Avoid_: makro.

**karar aktivitesi**: İçeriğe bakıp seçim yapan, tek ve dar bir model çağrısıyla tanımlı çıktılarını üreten aktivite. _Avoid_: AI adımı.

**stale**: Kontrolü artık bulunamadığı için yeniden öğretilmesi gereken aktivitenin durumu; akış o aktivitede durur. _Avoid_: bozuk.
