// ---- Idiomas da página do celular ----
// O PC manda o idioma do Vitral em <html lang>. A chave é o texto em português;
// a lista segue a ordem: en, es, fr, it, ru, ja, zh-CN.
var VI = (function () {
  'use strict';
  var D = {
    'Abra esta página pelo QR Code que aparece no Vitral do seu computador.': ['Open this page from the QR code shown by Vitral on your computer.', 'Abre esta página con el código QR que muestra Vitral en tu ordenador.', 'Ouvrez cette page avec le QR code affiché par Vitral sur votre ordinateur.', 'Apri questa pagina con il codice QR mostrato da Vitral sul tuo computer.', 'Откройте эту страницу по QR-коду, который показывает Vitral на компьютере.', 'パソコンの Vitral に表示される QR コードからこのページを開いてください。', '请用电脑上 Vitral 显示的二维码打开此页面。'],
    'conectando…': ['connecting…', 'conectando…', 'connexion…', 'connessione…', 'подключение…', '接続中…', '正在连接…'],
    'conectado': ['connected', 'conectado', 'connecté', 'connesso', 'подключено', '接続済み', '已连接'],
    'sem conexão': ['no connection', 'sin conexión', 'pas de connexion', 'nessuna connessione', 'нет связи', '接続なし', '未连接'],
    'A chave mudou no computador. Leia o QR Code de novo.': ['The key changed on the computer. Scan the QR code again.', 'La clave cambió en el ordenador. Escanea el código QR de nuevo.', 'La clé a changé sur l’ordinateur. Scannez à nouveau le QR code.', 'La chiave è cambiata sul computer. Scansiona di nuovo il codice QR.', 'Ключ на компьютере изменился. Отсканируйте QR-код ещё раз.', 'パソコンのキーが変わりました。QR コードをもう一度読み取ってください。', '电脑上的密钥已更改。请重新扫描二维码。'],
    'Mídia': ['Media', 'Multimedia', 'Médias', 'Media', 'Медиа', 'メディア', '媒体'],
    'Volume': ['Volume', 'Volumen', 'Volume', 'Volume', 'Громкость', '音量', '音量'],
    'Mudo': ['Mute', 'Silencio', 'Muet', 'Muto', 'Без звука', 'ミュート', '静音'],
    'Apresentação': ['Presentation', 'Presentación', 'Présentation', 'Presentazione', 'Презентация', 'プレゼンテーション', '演示'],
    'Começar': ['Start', 'Empezar', 'Démarrer', 'Inizia', 'Начать', '開始', '开始'],
    'Computador': ['Computer', 'Ordenador', 'Ordinateur', 'Computer', 'Компьютер', 'パソコン', '电脑'],
    'Área de trabalho': ['Desktop', 'Escritorio', 'Bureau', 'Desktop', 'Рабочий стол', 'デスクトップ', '桌面'],
    'Trocar janela': ['Switch window', 'Cambiar ventana', 'Changer de fenêtre', 'Cambia finestra', 'Сменить окно', 'ウィンドウ切替', '切换窗口'],
    'Bloquear': ['Lock', 'Bloquear', 'Verrouiller', 'Blocca', 'Заблокировать', 'ロック', '锁定'],
    'Deslize para mover · toque para clicar': ['Slide to move · tap to click', 'Desliza para mover · toca para hacer clic', 'Glissez pour déplacer · touchez pour cliquer', 'Scorri per muovere · tocca per cliccare', 'Ведите, чтобы двигать · нажмите, чтобы кликнуть', 'スライドで移動 · タップでクリック', '滑动移动 · 轻点单击'],
    'dois dedos: rolar · toque com dois dedos: botão direito': ['two fingers: scroll · two-finger tap: right click', 'dos dedos: desplazar · toque con dos dedos: clic derecho', 'deux doigts : défiler · toucher à deux doigts : clic droit', 'due dita: scorrere · tocco con due dita: tasto destro', 'два пальца: прокрутка · касание двумя пальцами: правая кнопка', '2 本指: スクロール · 2 本指タップ: 右クリック', '双指：滚动 · 双指轻点：右键'],
    'Esquerdo': ['Left', 'Izquierdo', 'Gauche', 'Sinistro', 'Левая', '左', '左键'],
    'Duplo': ['Double', 'Doble', 'Double', 'Doppio', 'Двойной', 'ダブル', '双击'],
    'Direito': ['Right', 'Derecho', 'Droit', 'Destro', 'Правая', '右', '右键'],
    'Teclado': ['Keyboard', 'Teclado', 'Clavier', 'Tastiera', 'Клавиатура', 'キーボード', '键盘'],
    'Digite e toque em Enviar': ['Type and tap Send', 'Escribe y toca Enviar', 'Tapez puis touchez Envoyer', 'Scrivi e tocca Invia', 'Введите текст и нажмите «Отправить»', '入力して「送信」をタップ', '输入后点“发送”'],
    'Enviar': ['Send', 'Enviar', 'Envoyer', 'Invia', 'Отправить', '送信', '发送'],
    'Apagar': ['Delete', 'Borrar', 'Effacer', 'Cancella', 'Стереть', '削除', '删除'],
    'Do computador (prateleira)': ['From the computer (shelf)', 'Del ordenador (estante)', 'Depuis l’ordinateur (étagère)', 'Dal computer (mensola)', 'С компьютера (полка)', 'パソコンから（シェルフ）', '来自电脑（暂存架）'],
    'Carregando…': ['Loading…', 'Cargando…', 'Chargement…', 'Caricamento…', 'Загрузка…', '読み込み中…', '正在加载…'],
    'Atualizar lista': ['Refresh list', 'Actualizar lista', 'Actualiser la liste', 'Aggiorna elenco', 'Обновить список', '一覧を更新', '刷新列表'],
    'Enviar para o computador': ['Send to the computer', 'Enviar al ordenador', 'Envoyer à l’ordinateur', 'Invia al computer', 'Отправить на компьютер', 'パソコンに送る', '发送到电脑'],
    'Escolher fotos ou arquivos': ['Choose photos or files', 'Elegir fotos o archivos', 'Choisir des photos ou des fichiers', 'Scegli foto o file', 'Выбрать фото или файлы', '写真やファイルを選ぶ', '选择照片或文件'],
    'Fotos e vídeos vão para Imagens › Vitral (celular); o resto para Downloads › Vitral (celular).': ['Photos and videos go to Pictures › Vitral (celular); everything else to Downloads › Vitral (celular).', 'Las fotos y vídeos van a Imágenes › Vitral (celular); lo demás a Descargas › Vitral (celular).', 'Les photos et vidéos vont dans Images › Vitral (celular) ; le reste dans Téléchargements › Vitral (celular).', 'Foto e video vanno in Immagini › Vitral (celular); il resto in Download › Vitral (celular).', 'Фото и видео попадают в «Изображения › Vitral (celular)», остальное — в «Загрузки › Vitral (celular)».', '写真と動画は「ピクチャ › Vitral (celular)」へ、その他は「ダウンロード › Vitral (celular)」へ保存されます。', '照片和视频存到“图片 › Vitral (celular)”，其他存到“下载 › Vitral (celular)”。'],
    'Área de transferência': ['Clipboard', 'Portapapeles', 'Presse-papiers', 'Appunti', 'Буфер обмена', 'クリップボード', '剪贴板'],
    'Escreva ou cole um texto': ['Write or paste some text', 'Escribe o pega un texto', 'Écrivez ou collez un texte', 'Scrivi o incolla un testo', 'Напишите или вставьте текст', 'テキストを入力または貼り付け', '输入或粘贴文字'],
    'Copiar no PC': ['Copy on PC', 'Copiar en el PC', 'Copier sur le PC', 'Copia sul PC', 'Копировать на ПК', 'PC にコピー', '复制到电脑'],
    'Pegar do PC': ['Get from PC', 'Traer del PC', 'Récupérer du PC', 'Prendi dal PC', 'Взять с ПК', 'PC から取得', '从电脑获取'],
    'Abrir um link no PC': ['Open a link on the PC', 'Abrir un enlace en el PC', 'Ouvrir un lien sur le PC', 'Apri un link sul PC', 'Открыть ссылку на ПК', 'PC でリンクを開く', '在电脑上打开链接'],
    'Abrir no navegador do PC': ['Open in the PC browser', 'Abrir en el navegador del PC', 'Ouvrir dans le navigateur du PC', 'Apri nel browser del PC', 'Открыть в браузере ПК', 'PC のブラウザーで開く', '在电脑浏览器中打开'],
    'Do computador': ['From the computer', 'Del ordenador', 'Depuis l’ordinateur', 'Dal computer', 'С компьютера', 'パソコンから', '来自电脑'],
    'No PC, digite na busca: celular seu texto': ['On the PC, type in search: send to phone your text', 'En el PC, escribe en la búsqueda: enviar al movil tu texto', 'Sur le PC, tapez dans la recherche : envoyer au telephone votre texte', 'Sul PC, scrivi nella ricerca: invia al telefono il tuo testo', 'На ПК введите в поиске: на телефон ваш текст', 'PC の検索に入力: スマホに送る テキスト', '在电脑搜索中输入：发送到手机 你的文字'],
    'Controle': ['Control', 'Control', 'Contrôle', 'Controllo', 'Пульт', '操作', '控制'],
    'Mouse': ['Mouse', 'Ratón', 'Souris', 'Mouse', 'Мышь', 'マウス', '鼠标'],
    'Arquivos': ['Files', 'Archivos', 'Fichiers', 'File', 'Файлы', 'ファイル', '文件'],
    'Texto': ['Text', 'Texto', 'Texte', 'Testo', 'Текст', 'テキスト', '文字'],
    'Celular': ['Phone', 'Móvil', 'Téléphone', 'Telefono', 'Телефон', 'スマホ', '手机'],
    'A prateleira está vazia. No PC, solte arquivos na ilha para eles aparecerem aqui.': ['The shelf is empty. On the PC, drop files on the island to see them here.', 'La estante está vacía. En el PC, suelta archivos en la isla para verlos aquí.', 'L’étagère est vide. Sur le PC, déposez des fichiers sur l’île pour les voir ici.', 'La mensola è vuota. Sul PC, trascina dei file sull’isola per vederli qui.', 'Полка пуста. На ПК перетащите файлы на остров, чтобы они появились здесь.', 'シェルフは空です。PC でファイルをアイランドにドロップするとここに表示されます。', '暂存架是空的。在电脑上把文件拖到灵动岛，就会显示在这里。'],
    'Baixar': ['Download', 'Descargar', 'Télécharger', 'Scarica', 'Скачать', 'ダウンロード', '下载'],
    'Baixando {0}…': ['Downloading {0}…', 'Descargando {0}…', 'Téléchargement de {0}…', 'Download di {0}…', 'Скачивание {0}…', '{0} をダウンロード中…', '正在下载 {0}…'],
    'Pronto: {0}': ['Done: {0}', 'Listo: {0}', 'Terminé : {0}', 'Fatto: {0}', 'Готово: {0}', '完了: {0}', '完成：{0}'],
    'Não deu para baixar {0}.': ['Could not download {0}.', 'No se pudo descargar {0}.', 'Impossible de télécharger {0}.', 'Impossibile scaricare {0}.', 'Не удалось скачать {0}.', '{0} をダウンロードできませんでした。', '无法下载 {0}。'],
    'Enviado: {0}': ['Sent: {0}', 'Enviado: {0}', 'Envoyé : {0}', 'Inviato: {0}', 'Отправлено: {0}', '送信済み: {0}', '已发送：{0}'],
    '{0} arquivos enviados.': ['{0} files sent.', '{0} archivos enviados.', '{0} fichiers envoyés.', '{0} file inviati.', 'Отправлено файлов: {0}.', '{0} 個のファイルを送信しました。', '已发送 {0} 个文件。'],
    'Enviando {0}…': ['Sending {0}…', 'Enviando {0}…', 'Envoi de {0}…', 'Invio di {0}…', 'Отправка {0}…', '{0} を送信中…', '正在发送 {0}…'],
    'O envio parou. Tente de novo.': ['The upload stopped. Try again.', 'El envío se detuvo. Inténtalo de nuevo.', 'L’envoi s’est arrêté. Réessayez.', 'L’invio si è interrotto. Riprova.', 'Отправка прервалась. Попробуйте ещё раз.', '送信が止まりました。もう一度お試しください。', '发送中断了，请重试。'],
    'Copiado no computador.': ['Copied on the computer.', 'Copiado en el ordenador.', 'Copié sur l’ordinateur.', 'Copiato sul computer.', 'Скопировано на компьютере.', 'パソコンにコピーしました。', '已复制到电脑。'],
    'O computador não deixou copiar agora.': ['The computer did not allow copying right now.', 'El ordenador no permitió copiar ahora.', 'L’ordinateur n’a pas permis la copie pour le moment.', 'Il computer non ha permesso di copiare ora.', 'Компьютер сейчас не разрешил копирование.', '今はパソコンでコピーできませんでした。', '电脑现在不允许复制。'],
    'Esperando a permissão no computador…': ['Waiting for permission on the computer…', 'Esperando el permiso en el ordenador…', 'En attente de l’autorisation sur l’ordinateur…', 'In attesa del permesso sul computer…', 'Ожидание разрешения на компьютере…', 'パソコンでの許可を待っています…', '正在等待电脑上的许可…'],
    'O computador não permitiu.': ['The computer did not allow it.', 'El ordenador no lo permitió.', 'L’ordinateur ne l’a pas permis.', 'Il computer non lo ha permesso.', 'Компьютер не разрешил.', 'パソコンで許可されませんでした。', '电脑没有允许。'],
    'Texto do PC copiado também no celular.': ['PC text copied on the phone too.', 'Texto del PC copiado también en el móvil.', 'Texte du PC copié aussi sur le téléphone.', 'Testo del PC copiato anche sul telefono.', 'Текст с ПК скопирован и на телефон.', 'PC のテキストをスマホにもコピーしました。', '电脑上的文字也已复制到手机。'],
    'Texto do PC acima (toque e segure para copiar).': ['PC text above (touch and hold to copy).', 'Texto del PC arriba (mantén pulsado para copiar).', 'Texte du PC ci-dessus (appui long pour copier).', 'Testo del PC qui sopra (tieni premuto per copiare).', 'Текст с ПК выше (нажмите и удерживайте, чтобы скопировать).', 'PC のテキストは上にあります（長押しでコピー）。', '电脑上的文字在上方（长按复制）。'],
    'A área de transferência do PC não tem texto.': ['The PC clipboard has no text.', 'El portapapeles del PC no tiene texto.', 'Le presse-papiers du PC ne contient pas de texte.', 'Gli appunti del PC non contengono testo.', 'В буфере обмена ПК нет текста.', 'PC のクリップボードにテキストがありません。', '电脑剪贴板里没有文字。'],
    'Aberto no computador.': ['Opened on the computer.', 'Abierto en el ordenador.', 'Ouvert sur l’ordinateur.', 'Aperto sul computer.', 'Открыто на компьютере.', 'パソコンで開きました。', '已在电脑上打开。'],
    'Esse endereço não parece um link.': ['That address does not look like a link.', 'Esa dirección no parece un enlace.', 'Cette adresse ne ressemble pas à un lien.', 'Questo indirizzo non sembra un link.', 'Этот адрес не похож на ссылку.', 'そのアドレスはリンクではないようです。', '这个地址看起来不像链接。'],
    'Abrir': ['Open', 'Abrir', 'Ouvrir', 'Apri', 'Открыть', '開く', '打开'],
    'Copiar': ['Copy', 'Copiar', 'Copier', 'Copia', 'Копировать', 'コピー', '复制'],
    'Copiado': ['Copied', 'Copiado', 'Copié', 'Copiato', 'Скопировано', 'コピー済み', '已复制']
  };
  var code = (document.documentElement.lang || 'pt').toLowerCase().split('-')[0];
  var col = ['en', 'es', 'fr', 'it', 'ru', 'ja', 'zh'].indexOf(code);

  function T(s, arg) {
    var row = col >= 0 ? D[s] : null;
    var out = row ? row[col] : s;
    return arg === undefined ? out : out.replace('{0}', arg);
  }

  // Troca os textos fixos da página (textos e placeholders).
  if (col >= 0) {
    var walk = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT, null);
    var n;
    while ((n = walk.nextNode())) {
      var s = n.nodeValue.trim();
      if (s && D[s]) n.nodeValue = n.nodeValue.replace(s, D[s][col]);
    }
    document.querySelectorAll('[placeholder]').forEach(function (e) {
      var p = e.getAttribute('placeholder');
      if (D[p]) e.setAttribute('placeholder', D[p][col]);
    });
  }
  return { T: T };
})();
