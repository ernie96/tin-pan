"""Tin Pan 2: Upload to AnyAudio, its form, warnings, API key and help. AnyAudio's own site is in English, so its
Services page, API tab and scopes keep their names."""

T = {
    # The menu and the Settings tab
    "Upload to _AnyAudio...": ["Încarcă pe _AnyAudio...", "_Надіслати на AnyAudio...", "_Subir a AnyAudio..."],
    "AnyAudio": ["AnyAudio", "AnyAudio", "AnyAudio"],
    "Set the AnyAudio API key...": ["Setează cheia API AnyAudio...", "Указати ключ API AnyAudio...", "Poner la clave API de AnyAudio..."],
    "Remove the AnyAudio API key": ["Elimină cheia API AnyAudio", "Вилучити ключ API AnyAudio", "Quitar la clave API de AnyAudio"],

    # The API key
    "AnyAudio API key": ["Cheia API AnyAudio", "Ключ API AnyAudio", "Clave API de AnyAudio"],
    "AnyAudio API _key": ["_Cheia API AnyAudio", "_Ключ API AnyAudio", "_Clave API de AnyAudio"],
    "Tin Pan uploads to AnyAudio (anyaud.io) with an API key you make there. Sign in on their site, go to Services from your home page, then the API tab, and make a new key. When it asks for the scope, choose only audio.upload, then press Copy to clipboard and paste the key here. Tin Pan keeps it encrypted on this computer and sends it only to AnyAudio.": [
        "Tin Pan încarcă pe AnyAudio (anyaud.io) cu o cheie API pe care o creezi acolo. Conectează-te pe site-ul lor, mergi din pagina ta principală la Services, apoi la fila API, și creează o cheie nouă. Când îți cere scope, alege doar audio.upload, apoi apasă Copy to clipboard și lipește cheia aici. Tin Pan o păstrează criptată pe acest calculator și o trimite doar către AnyAudio.",
        "Tin Pan надсилає на AnyAudio (anyaud.io) за допомогою ключа API, який ви створюєте там. Увійдіть на їхньому сайті, перейдіть зі своєї головної сторінки до Services, потім на вкладку API, і створіть новий ключ. Коли сайт запитає scope, виберіть лише audio.upload, потім натисніть Copy to clipboard і вставте ключ сюди. Tin Pan зберігає його зашифрованим на цьому комп'ютері й передає лише AnyAudio.",
        "Tin Pan sube a AnyAudio (anyaud.io) con una clave API que creas allí. Inicia sesión en su sitio, ve desde tu página de inicio a Services, luego a la pestaña API, y crea una clave nueva. Cuando te pida el scope, elige solo audio.upload, luego pulsa Copy to clipboard y pega la clave aquí. Tin Pan la guarda cifrada en este equipo y solo la envía a AnyAudio.",
    ],
    "That isn't an API key. Copy it from anyaud.io and paste it here.": [
        "Aceasta nu e o cheie API. Copiaz-o de pe anyaud.io și lipește-o aici.",
        "Це не ключ API. Скопіюйте його з anyaud.io і вставте сюди.",
        "Eso no es una clave API. Cópiala de anyaud.io y pégala aquí.",
    ],
    "The key couldn't be saved. Details are in the log.": ["Cheia nu a putut fi salvată. Detaliile sunt în jurnal.", "Не вдалося зберегти ключ. Подробиці в журналі.", "No se pudo guardar la clave. Los detalles están en el registro."],
    "AnyAudio API key saved.": ["Cheia API AnyAudio a fost salvată.", "Ключ API AnyAudio збережено.", "Clave API de AnyAudio guardada."],
    "AnyAudio API key removed from Tin Pan. It still works until you delete it on anyaud.io.": [
        "Cheia API AnyAudio a fost eliminată din Tin Pan. Funcționează în continuare până o ștergi pe anyaud.io.",
        "Ключ API AnyAudio вилучено з Tin Pan. Він діятиме, доки ви не видалите його на anyaud.io.",
        "Se quitó de Tin Pan la clave API de AnyAudio. Sigue funcionando hasta que la borres en anyaud.io.",
    ],
    "There's no AnyAudio API key. Set one in Settings, under AnyAudio.": [
        "Nu există o cheie API AnyAudio. Pune una în Setări, la AnyAudio.",
        "Немає ключа API AnyAudio. Укажіть його в Налаштуваннях, у розділі AnyAudio.",
        "No hay clave API de AnyAudio. Pon una en Configuración, en AnyAudio.",
    ],

    # The form
    "Upload to AnyAudio": ["Încarcă pe AnyAudio", "Надіслати на AnyAudio", "Subir a AnyAudio"],
    "Uploads {0} to your AnyAudio account and copies its link. Only upload songs you have the right to share, and tick every tag that fits: AnyAudio's terms ask for honest tags. The description can use basic Markdown.": [
        "Încarcă {0} în contul tău AnyAudio și îi copiază linkul. Încarcă doar melodii pe care ai dreptul să le distribui și bifează fiecare etichetă care se potrivește: condițiile AnyAudio cer etichete corecte. Descrierea poate folosi Markdown de bază.",
        "Надсилає «{0}» до вашого облікового запису AnyAudio й копіює посилання. Надсилайте лише пісні, якими маєте право ділитися, і позначте кожну мітку, що підходить: умови AnyAudio вимагають чесних міток. В описі можна використовувати базовий Markdown.",
        "Sube {0} a tu cuenta de AnyAudio y copia su enlace. Sube solo canciones que tengas derecho a compartir y marca todas las etiquetas que correspondan: los términos de AnyAudio piden etiquetas honestas. La descripción admite Markdown básico.",
    ],
    "Tags": ["Etichete", "Мітки", "Etiquetas"],
    "_Who can open it": ["_Cine o poate deschide", "_Хто може відкрити", "_Quién puede abrirla"],
    "Anyone with the link; it isn't listed": ["Oricine are linkul; nu apare în liste", "Усі, хто має посилання; у списках її немає", "Cualquiera con el enlace; no aparece en listas"],
    "Everyone; it's listed on AnyAudio": ["Toată lumea; apare în listele AnyAudio", "Усі; вона є у списках AnyAudio", "Todo el mundo; aparece en las listas de AnyAudio"],
    "Only people signed in to AnyAudio": ["Doar cei conectați la AnyAudio", "Лише ті, хто ввійшов в AnyAudio", "Solo quienes hayan iniciado sesión en AnyAudio"],
    "On its page": ["Pe pagina ei", "На її сторінці", "En su página"],
    "Comments are allowed": ["Comentariile sunt permise", "Коментарі дозволено", "Se permiten comentarios"],
    "Likes are allowed": ["Aprecierile sunt permise", "Уподобання дозволено", "Se permiten los me gusta"],
    "Everyone sees how often it was played": ["Toată lumea vede de câte ori a fost redată", "Усі бачать, скільки разів її відтворили", "Todo el mundo ve cuántas veces se ha reproducido"],
    "Everyone sees how often it was downloaded": ["Toată lumea vede de câte ori a fost descărcată", "Усі бачать, скільки разів її завантажили", "Todo el mundo ve cuántas veces se ha descargado"],
    "MP3 or FLAC _file to send (empty sends the song as an MP3)": ["_Fișierul MP3 sau FLAC de trimis (gol trimite melodia ca MP3)", "_Файл MP3 або FLAC для надсилання (порожньо: пісня надсилається як MP3)", "_Archivo MP3 o FLAC que se envía (vacío envía la canción como MP3)"],
    "MP3 or FLAC files": ["Fișiere MP3 sau FLAC", "Файли MP3 або FLAC", "Archivos MP3 o FLAC"],
    "Choose the file to send to AnyAudio": ["Alege fișierul de trimis pe AnyAudio", "Виберіть файл для надсилання на AnyAudio", "Elige el archivo que se envía a AnyAudio"],
    "Your own _codes for it, separated by commas (optional)": ["C_odurile tale pentru ea, separate prin virgule (opțional)", "Ваші _коди для неї, через кому (необов'язково)", "Tus propios _códigos para ella, separados por comas (opcional)"],
    "_Publish date, like 2026-12-31 18:00 (empty is now)": ["Data _publicării, ca 2026-12-31 18:00 (gol înseamnă acum)", "_Дата публікації, як-от 2026-12-31 18:00 (порожньо: зараз)", "Fecha de _publicación, como 2026-12-31 18:00 (vacío es ahora)"],
    "Paid options": ["Opțiuni plătite", "Платні можливості", "Opciones de pago"],
    "Use a premium clip credit, for a bigger file": ["Folosește un credit pentru clip premium, pentru un fișier mai mare", "Використати кредит преміум-кліпу, для більшого файлу", "Usar un crédito de clip premium, para un archivo más grande"],
    "Promote it, for a promotion credit now and one more each day": ["Promoveaz-o, pentru un credit de promovare acum și încă unul în fiecare zi", "Просувати її за один кредит просування зараз і ще один щодня", "Promocionarla, por un crédito de promoción ahora y otro más cada día"],

    # The warnings
    "Warning: this may break AnyAudio's terms": ["Atenție: asta poate încălca condițiile AnyAudio", "Увага: це може порушити умови AnyAudio", "Advertencia: esto puede incumplir los términos de AnyAudio"],
    "Songs made with Suno are AI generated. AnyAudio's terms make you responsible for tagging your clips honestly: where a tag describes your clip, you have to use it. If you upload an AI generated song without the AI generated tag, you may be breaking those terms. AnyAudio can change or delete the clip, and can suspend or ban your account.\n\nTake the AI generated tag off anyway?": [
        "Melodiile făcute cu Suno sunt generate cu AI. Condițiile AnyAudio te fac răspunzător de etichetarea corectă a clipurilor: dacă o etichetă îți descrie clipul, trebuie să o folosești. Dacă încarci o melodie generată cu AI fără eticheta AI generated, s-ar putea să încalci aceste condiții. AnyAudio poate modifica sau șterge clipul și îți poate suspenda sau bloca definitiv contul.\n\nScoți totuși eticheta AI generated?",
        "Пісні, зроблені в Suno, створені ШІ. За умовами AnyAudio ви відповідаєте за чесні мітки своїх кліпів: якщо мітка описує ваш кліп, її треба поставити. Якщо надіслати створену ШІ пісню без мітки AI generated, ви можете порушити ці умови. AnyAudio може змінити або видалити кліп, а також призупинити чи заблокувати ваш обліковий запис.\n\nУсе одно зняти мітку AI generated?",
        "Las canciones hechas con Suno están generadas con IA. Los términos de AnyAudio te hacen responsable de etiquetar tus clips con honestidad: si una etiqueta describe tu clip, tienes que usarla. Si subes una canción generada con IA sin la etiqueta AI generated, puede que estés incumpliendo esos términos. AnyAudio puede cambiar o borrar el clip, y puede suspender o bloquear tu cuenta.\n\n¿Quitar la etiqueta AI generated de todos modos?",
    ],
    "This uses a credit": ["Asta folosește un credit", "Це використає кредит", "Esto usa un crédito"],
    "This spends one of your premium clip credits on AnyAudio, for a file bigger than your account can usually send. Use one for this song?": [
        "Asta consumă unul dintre creditele tale pentru clipuri premium de pe AnyAudio, pentru un fișier mai mare decât poate trimite de obicei contul tău. Folosești unul pentru melodia asta?",
        "Це витратить один із ваших кредитів преміум-кліпів на AnyAudio, для файлу, більшого, ніж зазвичай дозволяє ваш обліковий запис. Використати кредит для цієї пісні?",
        "Esto gasta uno de tus créditos de clip premium en AnyAudio, para un archivo más grande de lo que tu cuenta puede enviar normalmente. ¿Usar uno para esta canción?",
    ],
    "This uses credits every day": ["Asta folosește credite în fiecare zi", "Це використовує кредити щодня", "Esto usa créditos cada día"],
    "Promoting spends one of your promotion credits on AnyAudio as soon as the song is up, and one more every day until you stop it on their site or run out. Promote this song?": [
        "Promovarea consumă unul dintre creditele tale de promovare de pe AnyAudio imediat ce melodia e încărcată și încă unul în fiecare zi, până o oprești pe site-ul lor sau rămâi fără credite. Promovezi melodia asta?",
        "Просування витрачає один із ваших кредитів просування на AnyAudio, щойно пісню надіслано, і ще один щодня, доки ви не зупините його на їхньому сайті або кредити не закінчаться. Просувати цю пісню?",
        "Promocionar gasta uno de tus créditos de promoción en AnyAudio en cuanto la canción está subida, y otro más cada día hasta que lo pares en su sitio o te quedes sin créditos. ¿Promocionar esta canción?",
    ],

    # What's missing in the form
    "AnyAudio needs a title.": ["AnyAudio cere un titlu.", "AnyAudio потребує назви.", "AnyAudio necesita un título."],
    "AnyAudio needs a description. A few words are enough.": ["AnyAudio cere o descriere. Câteva cuvinte ajung.", "AnyAudio потребує опису. Досить кількох слів.", "AnyAudio necesita una descripción. Bastan unas pocas palabras."],
    "AnyAudio needs at least one tag.": ["AnyAudio cere cel puțin o etichetă.", "AnyAudio потребує принаймні однієї мітки.", "AnyAudio necesita al menos una etiqueta."],
    "Choose an MP3 or FLAC file that's on this computer, or leave the file empty.": ["Alege un fișier MP3 sau FLAC de pe acest calculator ori lasă fișierul gol.", "Виберіть файл MP3 або FLAC на цьому комп'ютері або залиште поле файлу порожнім.", "Elige un archivo MP3 o FLAC que esté en este equipo, o deja el archivo vacío."],
    "Choose an MP3 or FLAC file to send. Tin Pan can only make one from the song on Windows.": ["Alege un fișier MP3 sau FLAC de trimis. Tin Pan poate face unul din melodie doar pe Windows.", "Виберіть файл MP3 або FLAC для надсилання. Tin Pan може зробити його з пісні лише у Windows.", "Elige un archivo MP3 o FLAC para enviar. Tin Pan solo puede crearlo a partir de la canción en Windows."],
    "Write the publish date like 2026-12-31 18:00, or leave it empty.": ["Scrie data publicării ca 2026-12-31 18:00 sau las-o goală.", "Напишіть дату публікації як 2026-12-31 18:00 або залиште поле порожнім.", "Escribe la fecha de publicación como 2026-12-31 18:00, o déjala vacía."],

    # The upload
    "Uploading {0} to AnyAudio.": ["Se încarcă {0} pe AnyAudio.", "Надсилаю «{0}» на AnyAudio.", "Subiendo {0} a AnyAudio."],
    "Uploaded {0} to AnyAudio. Link copied.": ["Am încărcat {0} pe AnyAudio. Link copiat.", "«{0}» надіслано на AnyAudio. Посилання скопійовано.", "Se subió {0} a AnyAudio. Enlace copiado."],
    "Uploaded {0} to AnyAudio, but its link couldn't be copied. It's {1}": ["Am încărcat {0} pe AnyAudio, dar linkul nu a putut fi copiat. Este {1}", "«{0}» надіслано на AnyAudio, але скопіювати посилання не вдалося. Ось воно: {1}", "Se subió {0} a AnyAudio, pero no se pudo copiar su enlace. Es {1}"],
    "AnyAudio's tags didn't load. Try again later.": ["Etichetele AnyAudio nu s-au încărcat. Încearcă din nou mai târziu.", "Мітки AnyAudio не завантажилися. Спробуйте пізніше.", "Las etiquetas de AnyAudio no se cargaron. Inténtalo más tarde."],
    "Tin Pan couldn't read {0}: {1}": ["Tin Pan nu a putut citi {0}: {1}", "Tin Pan не зміг прочитати «{0}»: {1}", "Tin Pan no pudo leer {0}: {1}"],
    "Tin Pan couldn't make an MP3 of this song. Choose an MP3 or FLAC file in the form instead.": ["Tin Pan nu a putut face un MP3 din melodia asta. Alege în formular un fișier MP3 sau FLAC.", "Tin Pan не зміг зробити MP3 із цієї пісні. Натомість виберіть у формі файл MP3 або FLAC.", "Tin Pan no pudo crear un MP3 de esta canción. Elige en el formulario un archivo MP3 o FLAC."],
    "Couldn't reach AnyAudio. Check your internet connection and try again.": ["Nu am putut ajunge la AnyAudio. Verifică-ți conexiunea la internet și încearcă din nou.", "Не вдалося зв'язатися з AnyAudio. Перевірте підключення до інтернету й спробуйте ще раз.", "No se pudo conectar con AnyAudio. Revisa tu conexión a internet y vuelve a intentarlo."],
    "The connection to AnyAudio broke off during the upload. Look at your clips on anyaud.io before you try again: the song may be there already.": [
        "Conexiunea cu AnyAudio s-a întrerupt în timpul încărcării. Uită-te la clipurile tale pe anyaud.io înainte să încerci din nou: melodia poate fi deja acolo.",
        "З'єднання з AnyAudio обірвалося під час надсилання. Перш ніж пробувати знову, перегляньте свої кліпи на anyaud.io: пісня може вже бути там.",
        "La conexión con AnyAudio se cortó durante la subida. Mira tus clips en anyaud.io antes de volver a intentarlo: puede que la canción ya esté allí.",
    ],
    "AnyAudio took the song but didn't give its link. It's with your clips on anyaud.io.": ["AnyAudio a primit melodia, dar nu i-a dat linkul. E printre clipurile tale pe anyaud.io.", "AnyAudio прийняв пісню, але не дав посилання. Вона серед ваших кліпів на anyaud.io.", "AnyAudio recibió la canción pero no dio su enlace. Está con tus clips en anyaud.io."],
    "AnyAudio says: {0}": ["AnyAudio spune: {0}", "AnyAudio повідомляє: {0}", "AnyAudio dice: {0}"],
    "AnyAudio didn't accept your API key. Set a new one in Settings, under AnyAudio.": ["AnyAudio nu ți-a acceptat cheia API. Pune una nouă în Setări, la AnyAudio.", "AnyAudio не прийняв ваш ключ API. Укажіть новий у Налаштуваннях, у розділі AnyAudio.", "AnyAudio no aceptó tu clave API. Pon una nueva en Configuración, en AnyAudio."],
    "AnyAudio didn't allow the upload. The API key needs the audio.upload scope.": ["AnyAudio nu a permis încărcarea. Cheia API are nevoie de scope-ul audio.upload.", "AnyAudio не дозволив надсилання. Ключу API потрібен scope audio.upload.", "AnyAudio no permitió la subida. La clave API necesita el scope audio.upload."],
    "AnyAudio takes no more uploads from you for now. Try again later.": ["AnyAudio nu mai primește încărcări de la tine deocamdată. Încearcă din nou mai târziu.", "AnyAudio поки що більше не приймає від вас пісень. Спробуйте пізніше.", "AnyAudio no admite más subidas tuyas por ahora. Inténtalo más tarde."],
    "AnyAudio didn't take the song (error {0}). Try again later.": ["AnyAudio nu a primit melodia (eroarea {0}). Încearcă din nou mai târziu.", "AnyAudio не прийняв пісню (помилка {0}). Спробуйте пізніше.", "AnyAudio no aceptó la canción (error {0}). Inténtalo más tarde."],

    # The key guide
    "Song menu, Sharing, Upload to AnyAudio sends a finished song to your account on AnyAudio (anyaud.io), a site for sharing audio, and copies its link. The first time, Tin Pan asks for an API key. You make it on their site, from your home page: Services, then the API tab, then a new key, with audio.upload as its only scope. Settings, AnyAudio sets another key or removes it.\nThe form has everything AnyAudio lets an upload set: title, description, tags, who can open it, comments, likes, what people see, your own codes, a publish date and the options that cost credits. AI generated is ticked to start with, and Tin Pan warns you if you take it off, because AnyAudio's terms ask for honest tags. On Windows the song is sent as an MP3. To send your own version, or on macOS and Linux, choose an MP3 or FLAC file. If AnyAudio doesn't take the song, opening the form again brings back what you filled in, except the options that cost credits.": [
        "Meniul Melodie, Partajare, Încarcă pe AnyAudio trimite o melodie terminată în contul tău de pe AnyAudio (anyaud.io), un site pentru distribuit audio, și îi copiază linkul. Prima dată, Tin Pan cere o cheie API. O creezi pe site-ul lor, din pagina ta principală: Services, apoi fila API, apoi o cheie nouă, cu audio.upload ca singur scope. Setări, AnyAudio pune altă cheie sau o elimină.\nFormularul are tot ce te lasă AnyAudio să alegi la încărcare: titlu, descriere, etichete, cine o poate deschide, comentarii, aprecieri, ce vede lumea, codurile tale, data publicării și opțiunile care costă credite. AI generated e bifată de la început, iar Tin Pan te avertizează dacă o scoți, fiindcă condițiile AnyAudio cer etichete corecte. Pe Windows melodia se trimite ca MP3. Ca să trimiți versiunea ta, sau pe macOS și Linux, alege un fișier MP3 sau FLAC. Dacă AnyAudio nu primește melodia, când deschizi din nou formularul găsești ce ai completat, în afară de opțiunile care costă credite.",
        "Меню «Пісня», «Поширення», «Надіслати на AnyAudio» надсилає готову пісню до вашого облікового запису на AnyAudio (anyaud.io), сайті для обміну аудіо, і копіює посилання. Першого разу Tin Pan просить ключ API. Його створюють на їхньому сайті, зі своєї головної сторінки: Services, потім вкладка API, потім новий ключ, де єдиний scope — audio.upload. У Налаштуваннях, AnyAudio, можна вказати інший ключ або вилучити його.\nФорма має все, що AnyAudio дозволяє задати: назву, опис, мітки, хто може відкрити, коментарі, уподобання, що бачать люди, ваші коди, дату публікації та можливості, які коштують кредитів. AI generated спочатку позначено, і Tin Pan попереджає, якщо ви її знімаєте, бо умови AnyAudio вимагають чесних міток. У Windows пісня надсилається як MP3. Щоб надіслати власну версію, а також у macOS і Linux, виберіть файл MP3 або FLAC. Якщо AnyAudio не прийме пісню, у знову відкритій формі буде те, що ви заповнили, крім можливостей, які коштують кредитів.",
        "El menú Canción, Compartir, Subir a AnyAudio envía una canción terminada a tu cuenta de AnyAudio (anyaud.io), un sitio para compartir audio, y copia su enlace. La primera vez, Tin Pan pide una clave API. La creas en su sitio, desde tu página de inicio: Services, luego la pestaña API, luego una clave nueva, con audio.upload como único scope. Configuración, AnyAudio pone otra clave o la quita.\nEl formulario tiene todo lo que AnyAudio deja elegir al subir: título, descripción, etiquetas, quién puede abrirla, comentarios, me gusta, lo que ve la gente, tus propios códigos, una fecha de publicación y las opciones que cuestan créditos. AI generated está marcada al principio, y Tin Pan te avisa si la quitas, porque los términos de AnyAudio piden etiquetas honestas. En Windows la canción se envía como MP3. Para enviar tu propia versión, o en macOS y Linux, elige un archivo MP3 o FLAC. Si AnyAudio no acepta la canción, al volver a abrir el formulario encuentras lo que habías rellenado, salvo las opciones que cuestan créditos.",
    ],
}
