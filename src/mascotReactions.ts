import type { Lang } from "./bridge";

const lines = {
  friendRequest: [["Кто-то хочет подружиться! Проверим заявки?", "Someone wants to be friends! Check your requests."]],
  friendOnline: [["Друг в сети! Пора собирать рюкзаки.", "A friend is online! Time to pack our bags."]],
  gameInvite: [["Нас зовут в мир! Я уже у портала.", "We’ve been invited! I’m at the portal."]],
  serverReady: [["Сервер готов! Заходи с этого компьютера.", "Server ready! Join from this computer."]],
  dropHover: [["Лови момент, я уже подставила лапки!", "Drop it here, my paws are ready!"]],
  dropImported: [["Поймала! Всё на месте.", "Caught it! All in place."], ["Готово! Даже хвостом вильнуть успела.", "Done! With time for a tail wag."]],
  dropUnsupported: [["С этим файлом я не справилась. Попробуем другой?", "I couldn't handle that file. Try another?"]],
  reward3: [["За мной теперь тянется янтарный шлейф!", "Look at my new amber trail!"]],
  reward10: [["На свитере зажглось северное сияние!", "The northern lights are dancing on my sweater!"]],
  reward30: [["У нас новый спутник! Видишь огонёк?", "A little wisp has joined us! Can you see it?"]],
  reward100: [["Серебряная шубка и бирюзовое пламя мне идут?", "How do you like my silver coat and turquoise flame?"]],
  reward1000: [["Я Кицунэ! Пересчитаешь все девять хвостов?", "I’m a Kitsune! Can you count all nine tails?"]],
  jubilee10: [["Десять дней вместе! Лови мандаринки!", "Ten days together! Catch those tangerines!"]],
  jubilee100: [["Сто дней подряд! Я зажгла для тебя всё небо!", "A hundred days in a row! I lit up the sky for you!"]],
  jubilee1000: [["Тысяча дней вместе! Все девять хвостов салютуют тебе!", "A thousand days together! All nine tails salute you!"]],
  rain: [
    ["Слышишь дождик? Я спрячусь под ёлкой!", "Hear the rain? I’ll shelter under a fir!"],
    ["Ой, капля на носу!", "A raindrop landed on my nose!"],
  ],
  snow: [
    ["Снег пошёл! Оставим следы?", "It’s snowing! Let’s leave paw prints!"],
    ["Поймала снежинку за ушком!", "Caught a snowflake behind my ear!"],
  ],
  clear: [
    ["Ни облачка! Какой простор!", "Not a cloud in sight!"],
    ["Небо прояснилось. Прогуляемся?", "The sky cleared up. Shall we go for a walk?"],
  ],
  cloudy: [
    ["В тумане даже хвост едва видно.", "I can barely see my tail in this mist."],
    ["Облака укутали поляну.", "Clouds have wrapped up the grove."],
  ],
  out_of_memory: [["Игре не хватило памяти. Давай добавим ОЗУ.", "The game ran out of memory. Let’s give it more RAM."]],
  wrong_java: [["Эта версия Java не подходит игре или моду.", "This Java version doesn’t match the game or a mod."]],
  missing_mod_dep: [["Похоже, мод не нашёл нужную библиотеку.", "Looks like a mod couldn’t find a required library."]],
  graphics_driver: [["Я нашла ошибку графики. Проверь шейдеры и драйвер.", "I found a graphics error. Check the shaders and driver."]],
  unknown_crash: [["Не смогла определить причину. Заглянем в журнал?", "I couldn’t find the cause. Shall we check the log?"]],
  accountAdded: [
    ["Добро пожаловать на поляну!","Welcome to the grove!"],
    ["Новый друг! Давай знакомиться.","A new friend! Let's get acquainted."],
    ["Ещё одна пара следов на снегу!","Another set of tracks in the snow!"],
    ["Запомнила твой ник. Пойдём строить?","Got your name. Shall we build?"],
  ],
  switched: [
    ["А я тебя по шагам узнала!","I knew it was you by your footsteps!"],
    ["С возвращением! Твой мир ждёт.","Welcome back! Your world awaits."],
    ["Твоя очередь вести экспедицию!","Your turn to lead the expedition!"],
    ["Знакомый след. Рада тебя видеть!","Familiar tracks. Good to see you!"],
  ],
  autoFixed: [["Проверила моды!", "I checked your mods!"]],
  migrated: [["Перенесла сборку!", "I moved your instance!"]],
  externalFound: [["Нашла твои сборки! Уже приготовила им место в лесу.", "Found your instances! I’ve made room for them in the forest."]],
  externalImported: [["С возвращением домой! Сборка на месте, а оригинал я сберегла.", "Welcome home! Your instance is here, and I kept the original safe."]],
  created: [
    ["Новая сборка, новая история!","New instance, new story!"],
    ["Для этой сборки я выкопала отдельную норку.","I dug a separate den for this instance."],
    ["Всё готово. Как назовём первый мир?","All set. What shall we call the first world?"],
    ["У этой сборки своя поляна!","This instance has a grove of its own!"],
  ],
  greet: [
    ["Привет! Я тебе место у ёлки оставила.","Hi! I saved you a spot by the pine."],
    ["Вот и ты! Куда сегодня отправимся?","There you are! Where to today?"],
    ["Слышишь, как хрустит снег? Пойдём!","Hear the snow crunch? Let's go!"],
    ["Хвост расчёсан. К приключениям готова!","Tail brushed. Ready for adventure!"],
  ],
  idle: [
    ["А если построить дом прямо на ёлке?","What if we built a house in a pine tree?"],
    ["Тсс… Кажется, в снегу кто-то шуршит.","Shh… Something's rustling in the snow."],
    ["Я тут пока следы зайца посчитаю.","I'll count the rabbit tracks while we wait."],
    ["Можно я свернусь клубочком на минутку?","Mind if I curl up for a minute?"],
    ["У поляны есть секрет. Под корнями!","This grove has a secret. Look under the roots!"],
  ],
  classicVersion: [
    ["Ого, настоящая классика!","Whoa, a real classic!"],
    ["Туда ещё не ступала моя лапа.","I've never set paw in that world."],
    ["В старых мирах и закаты другие.","Even sunsets feel different back then."],
    ["Назад во времена первых домиков из земли!","Back to the days of dirt huts!"],
  ],
  release: [
    ["Новый мир или заглянем в старый дом?","A new world or a visit to the old homestead?"],
    ["Проверим, что за тем холмом?","Shall we see what's over that hill?"],
    ["Первый факел у входа — для меня!","Leave the first torch by the door for me!"],
    ["Давай поищем деревню у реки.","Let's find a village by the river."],
  ],
  optifine: [
    ["OptiFine! Присмотримся к каждой хвоинке?","OptiFine! Shall we zoom in on the pines?"],
    ["Настроим тени на поляне?","Shall we tune the shadows in the grove?"],
  ],
  forge: [
    ["Forge! Слышу звон наковальни.","Forge! I hear the anvil ringing."],
    ["Какие моды выкуем сегодня?","What mods shall we forge today?"],
  ],
  quilt: [
    ["Quilt! Сошьём моды в тёплый плед?","Quilt! Let's stitch a cosy modpack."],
    ["Я уже выбрала лоскуток с лисичками.","I picked a patch with foxes on it."],
  ],
  optifineDone: [
    ["OptiFine на месте! Попробуй зум.","OptiFine is in! Try the zoom."],
    ["OptiFine готов. Загляни в настройки графики!","OptiFine is ready. Check your video settings!"],
  ],
  forgeDone: [
    ["Forge готов! За первым модом?","Forge is ready! Let's pick a mod."],
    ["Кузница Forge открыта!","The Forge is open!"],
  ],
  quiltDone: [
    ["Quilt готов! Можно добавлять моды.","Quilt is ready for mods!"],
    ["Quilt установлен. Какой мод пришьём первым?","Quilt is installed. Which mod goes first?"],
  ],
  fabric: [
    ["Fabric! Сошьём сборку по мерке?","Fabric! Fancy a tailor-made pack?"],
    ["Катушка ниток у меня уже есть!","I've already got a spool of thread!"],
    ["С Fabric начнём с пары любимых модов.","Let's start Fabric with a couple of favourites."],
    ["Какой мод первым пришьём к Fabric?","What shall we stitch onto Fabric first?"],
  ],
  neoforge: [
    ["NeoForge! Слышу звон наковальни.","NeoForge! I can hear the anvil."],
    ["Хвост подальше от искр. Куём сборку!","Tail clear of the sparks. Let's forge a pack!"],
    ["Меха раздула, кузница готова!","I've worked the bellows. The forge is ready!"],
    ["Что сегодня выкуем в NeoForge?","What shall we forge in NeoForge today?"],
  ],
  catalog: [
    ["О, Modrinth! За чем охотимся?","Oh, Modrinth! What are we hunting for?"],
    ["Тут столько всего, аж уши торчком!","So many choices, my ears perked right up!"],
    ["Поищем что-нибудь для уютного дома?","Shall we look for something cosy for the house?"],
    ["Чую свежие моды!","I smell fresh mods!"],
  ],
  mod: [
    ["Мод установлен, можно тестить!","Mod installed. Time to try it out!"],
    ["Ещё один мод в нашей коллекции!","Another mod for our collection!"],
    ["Готово! Посмотрим, что изменилось?","Done! Shall we see what's changed?"],
    ["Мод на месте. Я первая на испытания!","Mod in place. I call first dibs on testing!"],
  ],
  presetDone: [
    ["Пак проверен! Я уже виляю хвостом. Загляни в отчёт!", "Pack checked! My tail’s wagging. Take a look at the report!"],
    ["Готово! Я собрала итоги установки для тебя.", "All done! I put together your installation report."],
  ],
  recommended: [
    ["Присмотримся? Этот мод есть для твоей версии!","Take a look! This mod supports your version."],
    ["Нашла след, который ведёт прямо к этому моду.","I followed a trail straight to this mod."],
    ["Любопытный выбор. Заглянем под обложку?","Interesting pick. Shall we take a closer look?"],
    ["Я сверила версию и загрузчик. Всё сходится!","I checked the version and loader. Both match!"],
  ],
  backupWorld: [
    ["Мир в ZIP! Теперь можно копать прямо вниз.","World backed up! Now you can dig straight down."],
    ["Спрятала копию в надёжной норке.","I tucked a copy away in a safe den."],
    ["Бэкап готов. Даже крипер не страшен!","Backup ready. Bring on the creepers!"],
    ["Каждый блок на месте, я проверила.","Every block is packed away."],
  ],
  exportedPack: [
    ["Сборка упакована. Кому отправим?","Pack ready! Who's getting it?"],
    ["Перевязала архив мандариновой лентой!","I tied an orange ribbon around the pack!"],
    ["Всё готово для друзей. Миры остались дома.","Ready for friends. Your worlds stayed home."],
    ["Сборка готова к путешествию!","Your pack is ready to travel!"],
  ],
  buildSearch: [
    ["Ищу чертежи! Оставим место для лисьей норы?", "Looking for blueprints! Can we leave room for a fox den?"],
    ["Пока я ищу, присмотри ровную полянку.", "Pick out a nice flat clearing while I search."],
  ],
  buildDownloaded: [
    ["Чертёж уже в сборке! Я за блоками, а ты за шалкерами.", "Blueprint saved! I'll grab the blocks, you get the shulker boxes."],
    ["Постройка в «Моих схематиках»! Где заложим первый блок?", "Saved to My schematics! Where shall we place the first block?"],
  ],
  schematicMaterials: [
    ["Ого, сколько блоков! Пора заводить ферму и готовить шалкеры.", "So many blocks! Time to start a farm and pack some shulker boxes."],
    ["Я всё пересчитала! Давай соберём припасы для стройки.", "I counted every block! Let's gather our building supplies."],
  ],
  schematicImported: [
    ["Схематика на месте! Набери побольше блоков и шалкеров.","Schematic ready! Stock up on blocks and shulker boxes."],
    ["Чертёж у меня в лапках. С какого блока начнём?","I've got the plans in my paws. Which block goes first?"],
  ],
  litematicaInstalled: [
    ["Всё для схематик готово! Построим домик в хвойном лесу?","Ready to build! How about a cabin in the pines?"],
    ["Моды на месте! Я займусь крышей, а ты фундаментом?","Mods installed! I'll take the roof. Can you start the foundations?"],
  ],
  resourcePack: [
    ["Ресурспак на месте! Загляни в настройки игры.","Pack installed! Check your game settings."],
    ["Интересно, как теперь выглядит снег?","I wonder how the snow looks now!"],
    ["Примерим новые текстуры на нашу поляну?","Shall we try the new textures in our grove?"],
    ["Пак скачан. Осталось включить его в игре!","Pack downloaded. Enable it in game!"],
  ],
  skinPlay: [
    ["Узнаю твой скин! Удачной игры!","I recognise that skin! Have fun!"],
    ["Твой рисунок отправился в Minecraft!","Your artwork is off to Minecraft!"],
    ["Все пиксели на месте. В путь!","Every pixel is ready. Off we go!"],
    ["Загляни в F5, покажи свой наряд!","Press F5 to show off your outfit!"],
  ],
  shaderPack: [
    ["Шейдер на месте! Поймаем закат у реки?","Shader installed! Sunset by the river?"],
    ["Шейдер скачан. Хочу увидеть снег в лунном свете!","Shader downloaded. I want to see moonlit snow!"],
    ["Готово! Как думаешь, моя тень тоже пушистая?","All set! Do you think my shadow is fluffy too?"],
    ["Шейдер в папке. Пойдём смотреть на звёзды!","Shader saved. Let's go stargazing!"],
  ],
  shader: [
    ["Готово! Теперь хочу увидеть закат.","All set! Now I want to see the sunset."],
    ["Посмотрим, как свет пробивается сквозь хвою?","Let's see the light filter through the pines."],
    ["Установлено! Проверим отражения у озера?","Installed! Shall we check the lake reflections?"],
    ["Свет, тени… и мой пушистый силуэт!","Light, shadows… and my fluffy silhouette!"],
  ],
  pack: [
    ["Сборка готова! У неё свой профиль.","Pack ready! It has its own profile."],
    ["Целая сборка! С чего начнём?","A whole pack! Where do we start?"],
    ["Новый профиль на месте. Заглянем?","New profile ready. Shall we take a peek?"],
    ["Для сборки я нашла отдельную норку.","I found a separate den for this pack."],
  ],
  enabled: [
    ["Мод снова в деле!","That mod is back in action!"],
    ["Включила. Проверим при запуске?","Enabled. Shall we test it on launch?"],
    ["С возвращением в сборку!","Welcome back to the pack!"],
    ["Один щелчок — и мод включён.","One click and the mod is on."],
  ],
  disabled: [
    ["Мод отдыхает. Файл на месте.","Mod resting. File still here."],
    ["Выключила. Можно вернуть одним щелчком.","Disabled. One click brings it back."],
    ["Попробуем сыграть без него?","Shall we try playing without it?"],
    ["Пока оставим этот мод в норке.","Let's leave that mod in the den for now."],
  ],
  skins: [
    ["Я на макушке. Кисточка у тебя!","I'll sit up here. You've got the brush!"],
    ["Только ушки мне не закрась!","Just keep the paint off my ears!"],
    ["Как насчёт свитера с лисичкой?","How about a fox sweater?"],
    ["Сверху отлично видно каждый пиксель.","I can see every pixel from up here."],
  ],
  brush: [
    ["Вот этот штрих мне нравится!","I like that stroke!"],
    ["Пиксель за пикселем… уже узнаю тебя!","Pixel by pixel… I recognise you already!"],
    ["Как ловко ты орудуешь кистью!","You're handy with that brush!"],
    ["Я бы лапкой так ровно не смогла.","My paws could never paint that neatly."],
  ],
  fill: [
    ["Ого, целое море краски!","Whoa, a whole sea of paint!"],
    ["Раз — и весь участок закрашен!","One splash and the whole area is filled!"],
    ["Этот цвет видно даже с макушки.","I can see that colour from up here."],
    ["Хорошо, что я выше уровня краски!","Good thing I'm above the paint line!"],
  ],
  overlay: [
    ["Снаружи можно добавить капюшон!","You could add a hood on the outer layer!"],
    ["Второй слой — самое место для шарфа.","The outer layer is perfect for a scarf."],
    ["А если добавить объёмные карманы?","How about some raised pockets?"],
    ["Тут можно нарисовать шапку с ушками.","You could paint a hat with ears here."],
  ],
  classic: [
    ["Classic! Четыре пикселя на рукав.","Classic! Four pixels per sleeve."],
    ["На широком рукаве поместится узор.","Room for a pattern on those wide sleeves."],
    ["Вот теперь можно рисовать манжеты!","Now there's room for cuffs!"],
    ["Широкие рукава — как у моего свитера.","Wide sleeves, just like my sweater."],
  ],
  slim: [
    ["Slim! На рукав осталось три пикселя.","Slim! Three pixels per sleeve."],
    ["Тонкие рукава, аккуратные швы.","Narrow sleeves, neat seams."],
    ["Проверим узор на узком рукаве?","Shall we check the pattern on that slim sleeve?"],
    ["Рукава стали уже. Как тебе?","The sleeves are slimmer. Like them?"],
  ],
  saved: [
    ["Обновка сохранена в профиле!","Your new look is saved to your profile!"],
    ["Получилось! Покрутись, я посмотрю.","Saved! Give me a twirl."],
    ["Скин сохранён. Узнаю тебя издалека!","Skin saved. I'll spot you from miles away!"],
    ["Всё сохранила, ни пикселя не потеряла.","Saved every last pixel."],
  ],
  memory: [
    ["Больше шести гигабайт! Место для большой сборки.","Over six gigabytes! Room for a big pack."],
    ["Оставь немного памяти и для самой поляны.","Save a little memory for the grove too."],
    ["Ого, сколько памяти отвели игре!","That's a lot of memory for the game!"],
    ["Большая сборка на подходе?","Planning a big modpack?"],
  ],
  java: [
    ["Качаем Java. Я пока заварю чай.","Downloading Java. I'll put the kettle on."],
    ["Java в пути! Чашки уже на столе.","Java's on the way! Cups are on the table."],
    ["Слежу за загрузкой Java обоими ушами.","Both ears tuned to the Java download."],
    ["Дождёмся Java и отправимся в путь.","Once Java arrives, we're off."],
  ],
  fruit: [
    ["Мандаринка! Мне одну дольку?","A tangerine! One slice for me?"],
    ["Пахнет Новым годом!","Smells like the holidays!"],
    ["Рыжая, прямо как я!","Orange, just like me!"],
    ["Эту приберегу на дорогу.","I'll save this one for the trip."],
  ],
  stroke: [
    ["Мур… ещё чуть-чуть за ушком!","Mmm… a little more behind the ear!"],
    ["Вот тут, да…","Right there, yes…"],
    ["Хвост сам завилял!","My tail's wagging all by itself!"],
    ["Ещё минутку, пожалуйста…","One more minute, please…"],
    ["У тебя такие тёплые руки!","Your hands are so warm!"],
  ],
  background: [
    ["Ух ты, какой вид с моей полянки!", "What a view from my little grove!"],
    ["Новый фон! А я всё ещё здесь.", "New scenery! I’m still here."],
    ["Как думаешь, мне идёт?", "Think it suits me?"],
  ],
  winter: [
    ["Снежинки! Лови одну на нос!","Snowflakes! Catch one on your nose!"],
    ["Мандаринки вернулись на поляну!","The tangerines are back!"],
    ["Пора доставать тёплые варежки.","Time to get the mittens out."],
    ["Снова снег! Где мои санки?","Snow again! Where's my sled?"],
  ],
  quiet: [
    ["Снегопад стих. Слышишь лес?","The snow has stopped. Hear the forest?"],
    ["Мандаринки припрячу до праздников.","I'll stash the tangerines until the holidays."],
    ["Теперь звёзды видно ещё лучше.","The stars are even clearer now."],
    ["Снежинки взяли выходной.","The snowflakes took the day off."],
  ],
  loaderDone: [
    ["Загрузчик установлен. Пора за модами!","Loader installed. Let's find some mods!"],
    ["Всё готово для модов!","All set for mods!"],
    ["Загрузчик на месте. Заглянем в каталог?","Loader ready. Shall we browse the catalogue?"],
    ["Теперь можно собирать свою сборку.","Now you can put together your own pack."],
  ],
  play: [
    ["Удачной игры!","Have fun!"],
    ["До встречи на поляне!","See you back in the grove!"],
    ["Я присмотрю за поляной. Вперёд!","I'll watch the grove. Off you go!"],
    ["Хорошего путешествия!","Have a great adventure!"],
  ],
  crash: [
    ["Что-то пошло не так. Загляни в журнал игры.","Something went wrong. Check the game log."],
    ["В журнале игры остались подсказки.","Look for clues in the game log."],
    ["Давай проверим последние строки журнала.","Let's check the last few log lines."],
    ["Поищем причину в журнале игры.","Let's look for the cause in the game log."],
  ],
  ready: [
    ["Всё готово. Отправляемся?","All set. Shall we go?"],
    ["Можно запускать игру!","Ready to launch!"],
    ["Готово! Я уже у тропинки.","Ready! I'm waiting by the trail."],
    ["Путь открыт. Вперёд!","The path is clear. Let's go!"],
  ],
} as const;

export type Reaction = keyof typeof lines;

export class MascotReactions {
  private previous = new Map<Reaction, number>();
  private event: Reaction = "greet";
  private report?: {updated:number; added:number; disabled:number};
  private lastPaint = -Infinity;
  private lastActivity = performance.now();
  private lastSpoken = this.lastActivity;

  constructor() {
    this.choose("greet");
  }

  activity = () => { this.lastActivity = performance.now(); };

  choose(event: Reaction, report?: {updated:number; added:number; disabled:number}) {
    const now = performance.now();
    if (event === "brush" || event === "fill") {
      if (now - this.lastPaint < 9000) return false;
      this.lastPaint = now;
    }
    const last = this.previous.get(event);
    const count = lines[event].length;
    const index = Math.floor(Math.random() * (last === undefined ? count : count - 1));
    this.previous.set(event, count > 1 && last !== undefined && index >= last ? index + 1 : index);
    this.event = event;
    this.report = report;
    this.lastActivity = this.lastSpoken = now;
    return true;
  }

  text(language: Lang) {
    const line = lines[this.event][this.previous.get(this.event)!][language === "ru" ? 0 : 1];
    if (!this.report || !this.recent) return line;
    const {updated, added, disabled} = this.report;
    return line + (language === "ru"
      ? ` Обновлено — ${updated}, добавлено зависимостей — ${added}, отключено — ${disabled}.`
      : ` Updated ${updated}, added ${added} dependencies, disabled ${disabled}.`);
  }

  get recent() { return performance.now() - this.lastSpoken < 6000; }
  get quiet() { return performance.now() - this.lastActivity >= 25000; }
}
