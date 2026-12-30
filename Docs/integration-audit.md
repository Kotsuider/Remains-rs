# Аудит интеграции Remains

[Все методы по механикам](method-audit.md) · [Все методы и пути (TSV)](integration-methods.tsv) · [Метрики переноса](metrics.md) · [Обычные вызовы](client-links.txt) · [Вызовы с черновиками](client-links-draft.txt)

Проверено 1769 методов из 147 классов. В основном коде 1036, переводов верхних уровней 741. Из них уже в основном коде 8. По исходникам AS3 найдено 3600 направленных связей. В группах взаимных вызовов 99 методов.

## Две сборки

Регистрация проверяется запросом по классу и имени без выполнения тела. Вызовы записаны отдельно на F1–F4, F7–F11 и G. Один метод учитывается один раз в столбце.

| Конфигурация | Собственная запись | Только предок | Без записи | Успешный dispatch | Основная аннотация | Частичная | Черновик |
|---|---:|---:|---:|---:|---:|---:|---:|
| Обычная | 966 | 162 | 641 | 70 | 81 | 45 | 1 |
| upper-draft | 1698 | 2 | 69 | 70 | 81 | 45 | 1 |

Число проверенных тиков в каждой сборке — 374. В тестовых комнатах без паузы на один шаг физики приходится одна последовательность Ctr.step → Snd.step → UnitPlayer.setSpeeds → Sats.step2 → Camera.calc → GUI.setCelObj → PipBuck.step. Это наблюдаемые вызовы внутри World.step, включая вызов setSpeeds из адаптера Land и setCelObj из частичного GUI.step. [Обычные сцены](client-frames.txt) · [Сцены upper-draft](client-frames-draft.txt)

Основных методов без собственной записи в таблице Runtime — 71. Из них поиск переходит в базовый класс в 2 случаях. Отсутствие записи не исключает прямой реализации на Rust или обработки в host.rs (например, Tile.Tile и Tile.updVisi).

Опубликовано 940 строк AIR. Значения, поля или класс объекта — 842, отдельный null — 23, undefined — 44, пустое тело — 31. Это прежние индивидуальные сценарии, без оценки покрытия веток. Проверки уровня 0 и игровые записи вне матриц сюда не входят.

## Точки входа

Из клиента через Runtime наблюдалось 32 прямых точек входа. От них в графе AS3 достижимы 89 методов, включая сами точки входа. От World.step — 640. Прямые вызовы Rust, super, события и динамические ссылки могут идти другими путями. Граф учитывает типы, видимые в экспорте, и не доказывает вызов в Rust.

| Получатель | Обычная сборка, вызывающие методы | upper-draft |
|---|---|---|
| fe.Res.getClass | fe.graph.Emitter.Emitter | fe.graph.Emitter.Emitter |
| fe.Res.guiText | fe.inter.GUI.GUI | fe.inter.GUI.GUI |
| fe.Res.pipText | fe.inter.GUI.GUI;fe.inter.PipPage.PipPage;fe.inter.PipPageApp.PipPageApp;fe.inter.PipPageOpt.PipPageOpt;fe.inter.PipPageOpt.setStatItem;fe.inter.PipPageOpt.updateLang | fe.inter.GUI.GUI;fe.inter.PipPage.PipPage;fe.inter.PipPageApp.PipPageApp;fe.inter.PipPageOpt.PipPageOpt;fe.inter.PipPageOpt.setStatItem;fe.inter.PipPageOpt.updateLang |
| fe.Res.txt | fe.Res.guiText;fe.Res.pipText;fe.inter.Ctr.Ctr;fe.inter.GUI.infoText;fe.serv.Item.Item | fe.Res.guiText;fe.Res.pipText;fe.inter.Ctr.Ctr;fe.inter.GUI.infoText;fe.serv.Item.Item |
| fe.Snd.ps | fe.inter.PipBuck.snd | fe.inter.PipBuck.snd |
| fe.Snd.step | fe.World.step | fe.World.step |
| fe.World.cur | fe.inter.GUI.setCelObj | fe.inter.GUI.setCelObj |
| fe.graph.Emitter.Emitter | fe.graph.Emitter.init | fe.graph.Emitter.init |
| fe.graph.Emitter.init | client | client |
| fe.graph.Grafon.Grafon | client | client |
| fe.graph.Grafon.createCursor | fe.graph.Grafon.createCursors | fe.graph.Grafon.createCursors |
| fe.graph.Grafon.createCursors | fe.graph.Grafon.Grafon | fe.graph.Grafon.Grafon |
| fe.inter.Camera.Camera | client | client |
| fe.inter.Camera.calc | client;fe.World.step | client;fe.World.step |
| fe.inter.Camera.setLoc | client;fe.World.step | client;fe.World.step |
| fe.inter.Camera.setZoom | client;fe.inter.Camera.setLoc | client;fe.inter.Camera.setLoc |
| fe.inter.Ctr.Ctr | client | client |
| fe.inter.Ctr.gotoDef | fe.inter.Ctr.Ctr | fe.inter.Ctr.Ctr |
| fe.inter.Ctr.step | fe.World.step | fe.World.step |
| fe.inter.Ctr.updateKeys | fe.inter.Ctr.Ctr | fe.inter.Ctr.Ctr |
| fe.inter.GUI.GUI | client | client |
| fe.inter.GUI.infoText | fe.weapon.Weapon.unloadWeapon | fe.weapon.Weapon.unloadWeapon |
| fe.inter.GUI.resizeScreen | client | client |
| fe.inter.GUI.setCelObj | fe.World.step | fe.World.step |
| fe.inter.GUI.setHolder | fe.inter.GUI.setWeapon | fe.inter.GUI.setWeapon |
| fe.inter.GUI.setSats | fe.inter.GUI.GUI | fe.inter.GUI.GUI |
| fe.inter.GUI.setWeapon | client | client |
| fe.inter.PipBuck.pageClick | client | client |
| fe.inter.PipBuck.setButtons | client;fe.inter.PipBuck.pageClick | client;fe.inter.PipBuck.pageClick |
| fe.inter.PipBuck.setPage | fe.inter.PipBuck.pageClick | fe.inter.PipBuck.pageClick |
| fe.inter.PipBuck.snd | fe.inter.PipBuck.pageClick;fe.inter.PipPage.page2Click | fe.inter.PipBuck.pageClick;fe.inter.PipPage.page2Click |
| fe.inter.PipBuck.step | fe.World.step | fe.World.step |
| fe.inter.PipPage.PipPage | client | client |
| fe.inter.PipPage.page2Click | client | client |
| fe.inter.PipPage.setButtons | fe.inter.PipPage.setStatus;fe.inter.PipPageOpt.setStatus | fe.inter.PipPage.setStatus;fe.inter.PipPageOpt.setStatus |
| fe.inter.PipPage.setSigns | fe.inter.PipPage.setStatus;fe.inter.PipPageOpt.setStatus | fe.inter.PipPage.setStatus;fe.inter.PipPageOpt.setStatus |
| fe.inter.PipPage.setStatItems | fe.inter.PipPage.setStatus;fe.inter.PipPageOpt.setStatus | fe.inter.PipPage.setStatus;fe.inter.PipPageOpt.setStatus |
| fe.inter.PipPage.setStatus | fe.inter.PipBuck.setPage | fe.inter.PipBuck.setPage |
| fe.inter.PipPage.setStyle | fe.inter.GUI.GUI;fe.inter.PipPage.PipPage;fe.inter.PipPageApp.PipPageApp;fe.inter.PipPageOpt.PipPageOpt | fe.inter.GUI.GUI;fe.inter.PipPage.PipPage;fe.inter.PipPageApp.PipPageApp;fe.inter.PipPageOpt.PipPageOpt |
| fe.inter.PipPage.setSubPages | fe.inter.PipPage.setStatus | fe.inter.PipPage.setStatus |
| fe.inter.PipPage.step | fe.inter.PipBuck.step | fe.inter.PipBuck.step |
| fe.inter.PipPageApp.PipPageApp | client | client |
| fe.inter.PipPageOpt.PipPageOpt | client | client |
| fe.inter.PipPageOpt.itemClick | client | client |
| fe.inter.PipPageOpt.optCheck | client | client |
| fe.inter.PipPageOpt.setStatItem | fe.inter.PipPage.setStatItems | fe.inter.PipPage.setStatItems |
| fe.inter.PipPageOpt.setStatus | client;fe.inter.PipPage.page2Click;fe.inter.PipPageOpt.itemClick | client;fe.inter.PipPage.page2Click;fe.inter.PipPageOpt.itemClick |
| fe.inter.PipPageOpt.setSubPages | fe.inter.PipPageOpt.setStatus | fe.inter.PipPageOpt.setStatus |
| fe.inter.PipPageOpt.updateLang | client | client |
| fe.inter.Sats.Sats | client | client |
| fe.inter.Sats.step2 | fe.World.step | fe.World.step |
| fe.loc.Location.addObj | client | client |
| fe.serv.Interact.receipt | client | client |
| fe.serv.Item.Item | client | client |
| fe.serv.Item.checkAuto | client | client |
| fe.serv.Item.itemTip | fe.serv.Item.Item | fe.serv.Item.Item |
| fe.serv.LootGen.init | client | client |
| fe.serv.Script.Script | fe.inter.GUI.GUI | fe.inter.GUI.GUI |
| fe.serv.Script.analiz | fe.serv.Script.Script | fe.serv.Script.Script |
| fe.unit.Invent.plusItem | client | client |
| fe.unit.Pers.Pers | client | client |
| fe.unit.Pers.getSkLevel | fe.unit.Pers.getWeapLevel | fe.unit.Pers.getWeapLevel |
| fe.unit.Pers.getWeapLevel | fe.weapon.Weapon.avail | fe.weapon.Weapon.avail |
| fe.unit.Pers.setAllSt | fe.unit.Pers.Pers | fe.unit.Pers.Pers |
| fe.unit.Pers.setGlobalDif | fe.unit.Pers.Pers | fe.unit.Pers.Pers |
| fe.unit.UnitPlayer.setSpeeds | client;fe.World.step | client;fe.World.step |
| fe.weapon.Weapon.avail | fe.inter.GUI.setWeapon | fe.inter.GUI.setWeapon |
| fe.weapon.Weapon.reloadWeapon | client | client |
| fe.weapon.Weapon.status | client | client |
| fe.weapon.Weapon.unloadWeapon | client | client |

Пары вызовов, отсутствующие в статическом графе AS3 — fe.World.step → fe.inter.Camera.setLoc, fe.World.step → fe.inter.GUI.setCelObj, fe.World.step → fe.unit.UnitPlayer.setSpeeds, fe.inter.PipPage.page2Click → fe.inter.PipPageOpt.setStatus, fe.inter.PipPage.setStatItems → fe.inter.PipPageOpt.setStatItem, fe.inter.PipPageApp.PipPageApp → fe.Res.pipText, fe.inter.PipPageApp.PipPageApp → fe.inter.PipPage.setStyle, fe.inter.PipPageOpt.PipPageOpt → fe.Res.pipText, fe.inter.PipPageOpt.PipPageOpt → fe.inter.PipPage.setStyle, fe.inter.PipPageOpt.setStatus → fe.inter.PipPage.setButtons, fe.inter.PipPageOpt.setStatus → fe.inter.PipPage.setSigns, fe.inter.PipPageOpt.setStatus → fe.inter.PipPage.setStatItems, fe.inter.PipPageOpt.setStatus → fe.inter.PipPageOpt.setSubPages, fe.weapon.Weapon.avail → fe.unit.Pers.getWeapLevel. Вызов GUI.setCelObj идёт через адаптер GUI.step. UnitPlayer.setSpeeds вызывается в адаптере Land.step перед симуляцией. В Weapon.avail обращение к pers идёт через приведение owner к UnitPlayer. Такие конструкции не учитываются в исходной иерархии. Статические кандидаты без успешного dispatch в этих сценах — fe.Pt.addVisual, fe.Res.addKeys, fe.Res.istxt, fe.graph.GrLoader.GrLoader, fe.inter.Appear.colorToTransform, fe.inter.Appear.load, fe.inter.Appear.setRGB, fe.inter.Appear.setTransforms, fe.inter.Ctr.checkKey, fe.inter.Ctr.load, fe.inter.Ctr.requestKey, fe.inter.Ctr.retKey, fe.inter.GUI.remStr, fe.inter.PipBuck.med, fe.inter.PipBuck.ritem1, fe.inter.PipBuck.ritem2, fe.inter.PipBuck.ritem3, fe.inter.PipBuck.setArmor, fe.inter.PipBuck.setRPanel, fe.inter.PipPage.red, fe.inter.PipPage.setStatItem, fe.inter.PipPage.updateLang, fe.inter.PipPage.yel, fe.inter.PipPageOpt.showSaveInfo, fe.inter.PipPageOpt.showSetKey, fe.unit.Pers.recalcXP, fe.unit.Pers.setForcLevel, fe.unit.Pers.xpProgress, fe.unit.Pers.xpProgress06, fe.weapon.Weapon.setAmmo.

## Жизненный цикл

В [GameSession](../crates/remains-client/src/session.rs) вызов [World.step](../crates/remains-logic/src/lifecycle.rs) идёт напрямую через адаптер. Он не является вызовом через lookup. Вход в перевод в основной сборке — да. Вложенные вызовы через Runtime учитываются в таблице выше. Наличие записи конструктора не подтверждает его выполнение. В таблице учтены прямые зависимости AS3 без собственной записи в обычной сборке. После включения черновиков остаётся проверить исходные поля, адаптеры Flash и события.

| Точка | Прямых зависимостей | Без своей записи | Из них остаётся с upper-draft |
|---|---:|---|---|
| World.World | 8 | fe.inter.Appear.Appear, fe.loc.Form.setForms | fe.loc.Form.setForms |
| World.step | 20 | fe.World.exitStep, fe.World.ggDieStep, fe.World.loadGame, fe.World.newGame1, fe.World.newGame2, fe.World.saveGame, fe.inter.GUI.step, fe.inter.PipBuck.onoff, fe.inter.Sats.onoff, fe.inter.Sats.step, fe.loc.Land.step, fe.unit.Invent.calcMass, fe.unit.Invent.calcWeaponMass | — |
| Land.Land | 5 | fe.loc.Land.buildRandomLand, fe.loc.Land.buildSpecifLand, fe.loc.Land.createMap, fe.loc.Land.prepareRooms | fe.loc.Land.createMap, fe.loc.Land.prepareRooms |
| Location.Location | 2 | fe.loc.Tile.Tile | fe.loc.Tile.Tile |
| UnitPlayer.UnitPlayer | 3 | fe.unit.UnitPon.UnitPon, visualPlayer.visualPlayer | visualPlayer.visualPlayer |
| Pers.Pers | 5 | — | — |
| Invent.Invent | 4 | fe.unit.Invent.addBegin, fe.unit.Invent.addLoad, fe.unit.Invent.addMin | — |
| Camera.Camera | 0 | — | — |
| GUI.GUI | 5 | — | — |
| PipBuck.PipBuck | 11 | fe.inter.PipPageInfo.PipPageInfo, fe.inter.PipPageInv.PipPageInv, fe.inter.PipPageMed.PipPageMed, fe.inter.PipPageStat.PipPageStat, fe.inter.PipPageVault.PipPageVault, fe.inter.PipPageVend.PipPageVend, fe.inter.PipPageWork.PipPageWork | — |
| Land.step | 4 | fe.loc.Location.step, fe.loc.Location.stepInvis, fe.serv.Script.step | — |

На графе от World.step даже с черновиками остаётся 26 методов без собственной записи. Для каждого показан один из кратчайших путей. Это кандидаты для проверки при достижении ветки, а не обязательные ошибки запуска. Реальный получатель у виртуального вызова может быть подклассом.

| Зависимость | Путь от World.step |
|---|---|
| fe.loc.Game.Game | fe.World.loadGame → fe.loc.Game.Game |
| fe.loc.Game.beginGame | fe.World.loadGame → fe.loc.Game.beginGame |
| fe.Pt.step | fe.loc.Land.step → fe.loc.Location.step → fe.Pt.step |
| fe.loc.Game.Encounter | fe.World.exitStep → fe.loc.Game.enterToCurLand → fe.loc.Game.Encounter |
| fe.loc.LandAct.LandAct | fe.World.loadGame → fe.loc.Game.Game → fe.loc.LandAct.LandAct |
| visualPlayer.visualPlayer | fe.World.loadGame → fe.unit.UnitPlayer.UnitPlayer → visualPlayer.visualPlayer |
| fe.Obj.getRasst2 | fe.loc.Land.step → fe.loc.Location.step → fe.unit.Unit.step → fe.Obj.getRasst2 |
| fe.loc.Game.setTrigger | fe.inter.GUI.step → fe.serv.Script.step → fe.serv.Script.com → fe.loc.Game.setTrigger |
| fe.loc.Game.upLandLevel | fe.inter.GUI.step → fe.serv.Script.step → fe.serv.Script.com → fe.loc.Game.upLandLevel |
| fe.loc.Land.createMap | fe.World.exitStep → fe.loc.Game.enterToCurLand → fe.loc.Land.Land → fe.loc.Land.createMap |
| fe.loc.Land.prepareRooms | fe.World.exitStep → fe.loc.Game.enterToCurLand → fe.loc.Land.Land → fe.loc.Land.prepareRooms |
| fe.loc.Quest.Quest | fe.World.loadGame → fe.loc.Game.init → fe.loc.Game.addQuest → fe.loc.Quest.Quest |
| fe.serv.BlitAnim.BlitAnim | fe.World.loadGame → fe.unit.UnitPlayer.UnitPlayer → fe.unit.Unit.getXmlParam → fe.serv.BlitAnim.BlitAnim |
| fe.Pt.Pt | fe.inter.Sats.step → fe.inter.Sats.setCel → fe.inter.SatsCel.SatsCel → fe.Obj.Obj → fe.Pt.Pt |
| fe.loc.Game.addLimit | fe.inter.GUI.step → fe.serv.Script.step → fe.serv.Script.com → fe.unit.Invent.take → fe.loc.Game.addLimit |
| fe.loc.Quest.showSub | fe.inter.GUI.step → fe.serv.Script.step → fe.serv.Script.com → fe.loc.Game.showQuest → fe.loc.Quest.showSub |
| fe.loc.Room.Room | fe.World.exitStep → fe.loc.Game.enterToCurLand → fe.loc.Land.Land → fe.loc.Land.prepareRooms → fe.loc.Room.Room |
| fe.weapon.Trasser.Trasser | fe.World.loadGame → fe.unit.UnitPlayer.attach → fe.weapon.WKick.WKick → fe.weapon.Weapon.Weapon → fe.weapon.Trasser.Trasser |
| fe.Obj.areaTest | fe.loc.Land.step → fe.loc.Location.step → fe.unit.Unit.step → fe.serv.Interact.step → fe.loc.Area.step → fe.Obj.areaTest |
| fe.Obj.copy | fe.World.loadGame → fe.unit.UnitPlayer.UnitPlayer → fe.unit.UnitPon.UnitPon → fe.unit.Unit.Unit → fe.serv.Interact.Interact → fe.Obj.copy |
| fe.loc.Quest.isResult | fe.inter.GUI.step → fe.serv.Script.step → fe.serv.Script.com → fe.loc.Game.closeQuest → fe.loc.Quest.closeSub → fe.loc.Quest.isResult |
| fe.loc.Quest.inc | fe.loc.Land.step → fe.loc.Location.step → fe.unit.Unit.step → fe.unit.Unit.die → fe.unit.Unit.runScript → fe.loc.Game.incQuests → fe.loc.Quest.inc |
| fe.loc.Tile.Tile | fe.World.exitStep → fe.loc.Game.enterToCurLand → fe.loc.Land.Land → fe.loc.Land.buildRandomLand → fe.loc.Land.newLoc → fe.loc.Location.Location → fe.loc.Tile.Tile |
| fe.loc.Tile.udar | fe.loc.Land.step → fe.loc.Location.step → fe.unit.Unit.step → fe.unit.Unit.run → fe.unit.Unit.destroyWall → fe.loc.Location.hitTile → fe.loc.Tile.udar |
| fe.loc.Game.getLimit | fe.World.loadGame → fe.loc.Location.out → fe.loc.Probation.out → fe.loc.Location.openAllPrize → fe.serv.Interact.loot → fe.serv.LootGen.lootCont → fe.serv.LootGen.newLoot → fe.loc.Game.getLimit |
| fe.loc.Area.setSize | fe.World.exitStep → fe.loc.Game.enterToCurLand → fe.loc.Land.Land → fe.loc.Land.buildRandomLand → fe.loc.Land.buildProbs → fe.loc.Land.buildProb → fe.loc.Location.createObj → fe.loc.CheckPoint.CheckPoint → fe.loc.Area.setSize |

### Методы уровней 0–5 без собственной записи

Сначала проверить обход через host или прямую функцию Rust. Для вызовов через Runtime проверить состояние после вызова, особенно при наследовании.

| Класс | Методы | Результат lookup |
|---|---|---|
| fe.AllData | AllData | - |
| fe.GameData | GameData | - |
| fe.Obj | areaTest, checkStay, copy, getRasst2, setArmor, setColor, setEye, setHair, setMorda, setVisible, udarBullet | - |
| fe.Pt | Pt, step | - |
| fe.Res | Res | - |
| fe.Snd | Snd | - |
| fe.TextLoader | TextLoader, funProgress | - |
| fe.graph.Displ | Displ | - |
| fe.graph.GrLoader | GrLoader | - |
| fe.inter.Consol | Consol | - |
| fe.loc.Area | save | inherited |
| fe.loc.Area | setSize | - |
| fe.loc.Bonus | save | inherited |
| fe.loc.Form | Form, setForms | - |
| fe.loc.Game | Encounter, Game, addLimit, beginGame, checkTravel, getLimit, setTrigger, upLandLevel | - |
| fe.loc.Land | createMap, drawMap, getAll, prepareRooms | - |
| fe.loc.LandAct | LandAct, calcProbs, load, save | - |
| fe.loc.LandLoader | ioErrorHandler | - |
| fe.loc.Quest | Quest, inc, isResult, save, showSub | - |
| fe.loc.Room | Room | - |
| fe.loc.Tile | Tile, mainFrame, udar, updVisi | - |
| fe.rooms.Rooms | Rooms | - |
| fe.rooms.RoomsCamp | RoomsCamp | - |
| fe.rooms.RoomsCanter | RoomsCanter | - |
| fe.rooms.RoomsEncl | RoomsEncl | - |
| fe.rooms.RoomsMane | RoomsMane | - |
| fe.rooms.RoomsMbase | RoomsMbase | - |
| fe.rooms.RoomsPi | RoomsPi | - |
| fe.rooms.RoomsPlant | RoomsPlant | - |
| fe.rooms.RoomsProb | RoomsProb | - |
| fe.rooms.RoomsSerial | RoomsSerial | - |
| fe.rooms.RoomsSerial2 | RoomsSerial2 | - |
| fe.rooms.RoomsSewer | RoomsSewer | - |
| fe.rooms.RoomsStable | RoomsStable | - |
| fe.serv.BlitAnim | BlitAnim | - |
| fe.serv.LootGen | LootGen | - |
| fe.weapon.Trasser | Trasser | - |
| visualPlayer | visualPlayer | - |

**fe.loc.Area.save**. В [remains-data](../crates/remains-data/src/classes/objects.rs) сохраняется поле `enabled`. При вызове через Runtime выбирается [Obj.save](../crates/remains-logic/src/native/base.rs#L126), возвращающий null. Вывод основан на реестре и коде обработчика. Проверить возврат объекта с этим полем через Runtime.call до подключения сохранений.

**fe.loc.Bonus.save**. В [remains-data](../crates/remains-data/src/classes/objects.rs) сохраняется поле `sost`. При вызове через Runtime выбирается [Obj.save](../crates/remains-logic/src/native/base.rs#L126), возвращающий null. Вывод основан на реестре и коде обработчика. Проверить возврат объекта с этим полем через Runtime.call до подключения сохранений.

## Пересечения ответственности

Общая AS3-метка обнаружена у 19 методов клиента или симуляции с основной логикой. Ещё 17 пересекаются с черновиками. Это список для ревизии. Он не означает, что обе версии выполняются за один тик. Эталонные переводы уровней 1–5 исключены.

| Метод | Клиент или симуляция | Логика | Какой код наблюдался |
|---|---|---|---|
| fe.World.step | [sim::tick](../crates/remains-sim/src/lib.rs#L243) | [logic::World_step](../crates/remains-logic/src/upper/level_26.rs#L5) | logic;sim |
| fe.loc.Box.checkShelf | [sim::run](../crates/remains-sim/src/objects.rs#L75) | [logic::box_check_shelf](../crates/remains-logic/src/native/box_obj.rs#L320) | sim |
| fe.loc.Box.checkWater | [sim::tick](../crates/remains-sim/src/objects.rs#L43) | [logic::Box_checkWater](../crates/remains-logic/src/upper/level_06.rs#L14941) | sim |
| fe.loc.Box.collisionTile | [sim::run](../crates/remains-sim/src/objects.rs#L75) | [logic::box_collision_tile](../crates/remains-logic/src/native/box_obj.rs#L339) | sim |
| fe.loc.Box.forces | [sim::tick](../crates/remains-sim/src/objects.rs#L43) | [logic::box_forces](../crates/remains-logic/src/native/box_obj.rs#L279) | sim |
| fe.loc.Box.run | [sim::run](../crates/remains-sim/src/objects.rs#L75) | [logic::Box_run](../crates/remains-logic/src/upper/level_06.rs#L14192) | sim |
| fe.loc.Box.step | [sim::tick](../crates/remains-sim/src/objects.rs#L43) | [logic::Box_step](../crates/remains-logic/src/upper/level_18.rs#L2117) | sim |
| fe.loc.Land.gotoLoc | [sim::tick_land](../crates/remains-sim/src/travel.rs#L76) | [logic::Land_gotoLoc](../crates/remains-logic/src/upper/level_15.rs#L2155) | sim |
| fe.loc.Location.lightAll | [sim::light_sources](../crates/remains-sim/src/lighting.rs#L207) | [logic::location_light_all](../crates/remains-logic/src/native/stage_three/world.rs#L1060) | — |
| fe.loc.Location.lighting | [sim::cast](../crates/remains-sim/src/lighting.rs#L69) | [logic::location_lighting](../crates/remains-logic/src/native/location.rs#L1194) | sim |
| fe.loc.Location.preStep | [sim::spawn](../crates/remains-sim/src/objects.rs#L199) | [logic::Location_preStep](../crates/remains-logic/src/upper/level_19.rs#L884) | sim |
| fe.loc.Location.step | [sim::step_objects](../crates/remains-sim/src/lib.rs#L275) | [logic::Location_step](../crates/remains-logic/src/upper/level_19.rs#L903) | sim |
| fe.unit.Invent.calcMass | [client::recount_items](../crates/remains-client/src/inventory.rs#L41) | [logic::Invent_calcMass](../crates/remains-logic/src/upper/level_08.rs#L2398) | client |
| fe.unit.Invent.calcWeaponMass | [client::recount_weapons](../crates/remains-client/src/inventory.rs#L63) | [logic::Invent_calcWeaponMass](../crates/remains-logic/src/upper/level_08.rs#L2444) | client |
| fe.unit.Pers.invMassParam | [sim::burden](../crates/remains-sim/src/pers.rs#L29) | [logic::Pers_invMassParam](../crates/remains-logic/src/upper/level_07.rs#L4954) | — |
| fe.unit.Unit.checkShelf | [sim::move_y](../crates/remains-sim/src/lib.rs#L771) | [logic::unit_check_shelf](../crates/remains-logic/src/native/units.rs#L458) | sim |
| fe.unit.Unit.checkStairs | [sim::climb](../crates/remains-sim/src/terrain.rs#L89) | [logic::unit_check_stairs](../crates/remains-logic/src/native/stage_two/units.rs#L516) | sim |
| fe.unit.Unit.checkWater | [sim::check_water](../crates/remains-sim/src/terrain.rs#L17) | [logic::Unit_checkWater](../crates/remains-logic/src/upper/level_10.rs#L1498) | sim |
| fe.unit.Unit.collisionAll | [sim::blocked](../crates/remains-sim/src/lib.rs#L352) | [logic::unit_collision_all](../crates/remains-logic/src/native/stage_two/units.rs#L444) | sim |
| fe.unit.Unit.collisionTile | [sim::blocked](../crates/remains-sim/src/lib.rs#L352) | [logic::unit_collision_tile](../crates/remains-logic/src/native/units.rs#L410) | sim |
| fe.unit.Unit.forces | [sim::forces](../crates/remains-sim/src/lib.rs#L360) | [logic::unit_forces](../crates/remains-logic/src/native/stage_two/units.rs#L134) | sim |
| fe.unit.Unit.outLoc | [sim::tick_land](../crates/remains-sim/src/travel.rs#L76) | [logic::unit_out_loc](../crates/remains-logic/src/native/stage_four/units.rs#L651) | sim |
| fe.unit.Unit.run | [sim::run](../crates/remains-sim/src/lib.rs#L645) | [logic::Unit_run](../crates/remains-logic/src/upper/level_15.rs#L16270) | sim |
| fe.unit.Unit.setVisPos | [client::set_pose](../crates/remains-client/src/graphics.rs#L256) | [logic::unit_set_vis_pos](../crates/remains-logic/src/native/units.rs#L551) | client |
| fe.unit.Unit.sit | [sim::control](../crates/remains-sim/src/lib.rs#L435) | [logic::unit_sit](../crates/remains-logic/src/native/units.rs#L385) | sim |
| fe.unit.Unit.step | [sim::tick](../crates/remains-sim/src/lib.rs#L243) | [logic::Unit_step](../crates/remains-logic/src/upper/level_15.rs#L15943) | sim |
| fe.unit.Unit.unsit | [sim::control](../crates/remains-sim/src/lib.rs#L435) | [logic::unit_unsit](../crates/remains-logic/src/native/stage_three/units.rs#L222) | sim |
| fe.unit.UnitPlayer.actions | [sim::actions](../crates/remains-sim/src/lib.rs#L398) | [logic::UnitPlayer_actions](../crates/remains-logic/src/upper/level_19.rs#L5846) | sim |
| fe.unit.UnitPlayer.animate | [client::advance](../crates/remains-client/src/animation.rs#L43) | [logic::UnitPlayer_animate](../crates/remains-logic/src/upper/level_07.rs#L7197) | client |
| fe.unit.UnitPlayer.control | [sim::control](../crates/remains-sim/src/lib.rs#L435), [sim::climb](../crates/remains-sim/src/terrain.rs#L89) | [logic::UnitPlayer_control](../crates/remains-logic/src/upper/level_18.rs#L12257) | sim |
| fe.unit.UnitPlayer.forces | [sim::forces](../crates/remains-sim/src/lib.rs#L360) | [logic::unit_player_forces](../crates/remains-logic/src/native/stage_two/player.rs#L4) | sim |
| fe.unit.UnitPlayer.getStayFrame | [client::advance](../crates/remains-client/src/animation.rs#L43) | [logic::unit_player_get_stay_frame](../crates/remains-logic/src/native/player.rs#L686) | client |
| fe.unit.UnitPlayer.outLoc | [sim::tick_land](../crates/remains-sim/src/travel.rs#L76) | [logic::UnitPlayer_outLoc](../crates/remains-logic/src/upper/level_15.rs#L21937) | sim |
| fe.unit.UnitPlayer.sit | [sim::control](../crates/remains-sim/src/lib.rs#L435) | [logic::unit_player_sit](../crates/remains-logic/src/native/stage_two/player.rs#L542) | sim |
| fe.unit.UnitPon.setWeaponPos | [sim::weapon_anchor](../crates/remains-sim/src/pony.rs#L40) | [logic::unit_pon_set_weapon_pos](../crates/remains-logic/src/native/stage_two/player.rs#L1302) | — |
| fe.unit.UnitPon.sndStep | [sim::step](../crates/remains-sim/src/pony.rs#L15) | [logic::unit_pon_snd_step](../crates/remains-logic/src/native/stage_two/player.rs#L1347) | — |

### Порядок устранения

1. В GameSession.tick оставить один вызов физики на тик. При подключении Land.step сравнить X, Y, scX, scY, опору и состояние воды до и после sync_motion. Повторный шаг игрока или ящиков приведёт к двойному перемещению.
2. [Camera.calc и setLoc](level-6-results.md) работают через Runtime. При подключении ввода проверить наведение мышью и преобразование координат.
3. В [inventory.rs](../crates/remains-client/src/inventory.rs) работают адаптеры calcMass и calcWeaponMass. [Сверка с AIR](integration-results.md) охватывает r32 и p32. Повторить её после подключения Pers.invMassParam, Invent.take и Weapon.create.
4. Для освещения сравнить сетки sim и logic на одной комнате. Для анимации сверить кадр и позицию на одинаковом тике. Отдельно проверить GUI с деревом из SWF.

## Как читать таблицу методов

- implementation показывает основной код, частичную реализацию и черновик. runtime и runtime_draft содержат источник регистрации. inherited означает выбор предка, прочерк означает отсутствие записи в lookup.
- called_by перечисляет подтверждённые успешные вызовы через dispatch. sites содержит точные места входа в функции. Звёздочка означает общую аннотацию нескольких методов. Пустая ячейка означает отсутствие наблюдения. Суффикс _draft обозначает отдельный прогон.
- deps и callers содержат исходящие и входящие связи AS3. client_AS3_path и world_AS3_path показывают по одному кратчайшему пути. missing_direct и nearest_missing относятся к реестру обычной сборки, nearest_missing_draft относится к экспериментальной. Путь из одного имени указывает на отсутствие записи у самого метода. dispatch_path собирается из наблюдавшихся пар вызовов за все сцены, включая отдельный корень World.step. Путь не гарантирует выполнения всей цепочки за один тик.
- cycle обозначает группу взаимных вызовов. rust_sources содержит аннотированные реализации и эталоны. AIR и report указывают тип наблюдения и строку отчёта. group и next дают первое действие по приоритету, остальные признаки сохраняются независимо.

## Повторная проверка

Выполнять последовательно из корня проекта после изменений кода или экспорта.

```powershell
python tools/client_hits.py C:\Remains
python tools/client_hits.py C:\Remains --draft
python tools/porting_map.py
python tools/integration_audit.py
python tools/integration_audit.py --check
```
