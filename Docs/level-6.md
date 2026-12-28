# Уровень 6 · план реализации

[Иерархия](porting-levels.md#level-6) · [Аудит](integration-audit.md) · [Эталонный перевод](../crates/remains-logic/src/upper/level_06.rs)

Блоки группируют зависимости. [Очередь игровых сценариев](strategy.md) определяет, какие методы берём в работу. Сверка и подключение отмечаются в [отчёте](level-6-results.md).

| Блок | Подсистема | Методов | Основной код | Частично |
|---|---|---:|---:|---:|
| 6.01 | Камера | 2 | 2 | 0 |
| 6.02 | Настройки и оболочка | 17 | 6 | 0 |
| 6.03 | Инвентарь и торговля | 15 | 0 | 0 |
| 6.04 | Статус и информация | 12 | 0 | 0 |
| 6.05 | Мир и взаимодействия | 9 | 0 | 0 |
| 6.06 | Физика и графика | 10 | 0 | 3 |
| 6.07 | Оружие и магия | 8 | 0 | 0 |
| 6.08 | Общие действия персонажей | 15 | 0 | 0 |
| 6.09 | Противники | 26 | 0 | 0 |
| 6.10 | Боссы | 8 | 0 | 0 |
| | **Всего** | **122** | **8** | **3** |

## 6.01 · Камера

Вход в комнату, слежение, границы, привязка цели и три режима F6. Сравнить координаты с AIR и применить их при отрисовке.

- **Camera** — `calc`, `setLoc`

## 6.02 · Настройки и оболочка

Проверить создание страниц на дереве SWF и изменение одного параметра. Запись настроек и слотов проверять только в изоляции.

- **PipPageOpt** — `PipPageOpt`, `itemClick`, `optCheck`, `statInfo`, `updateLang`
- **PipPageApp** — `PipPageApp`
- **PipPage** — `infoStr`
- **MainMenu** — `completeHandler`, `funContGame`, `funLoadSlot`, `funOverSlot`, `funVidOk`, `mainLoadOn`, `setMainLang`
- **World** — `ativateLand`, `saveConfig`, `saveToObj`

## 6.03 · Инвентарь и торговля

Сверить выбор предмета, горячую клавишу и массу. Проверить возврат из хранилища и границы количества покупки.

- **PipPageInv** — `PipPageInv`, `assignKey`, `showBottext`
- **PipPageVault** — `PipPageVault`, `showBottext`
- **PipPageVend** — `PipPageVend`, `itemRightClick`, `nsCh`, `sell`, `sellAll`
- **PipPageWork** — `PipPageWork`
- **Stand** — `showMass`
- **Invent** — `addArmor`, `minusItem`
- **Vendor** — `setRndBuys`

## 6.04 · Статус и информация

Сверить категории, информацию о персонаже и сообщения. Подключать обработчики только к существующим узлам SWF.

- **PipPageStat** — `PipPageStat`, `itemRightClick`, `setSubPages`, `statInfo`
- **PipPageInfo** — `PipPageInfo`, `infoUnit`
- **PipPageMed** — `PipPageMed`, `setSubPages`
- **GUI** — `allOn`, `bulb`, `floatText`
- **Sats** — `mMove`

## 6.05 · Мир и взаимодействия

Проверить выбор комнаты, сигнал, доступность добычи и сброс. Сохранить идентичность объектов Location.

- **Game** — `gotoLand`
- **Land** — `newRandomLoc`, `newTipLoc`
- **Interact** — `shine`, `signal`
- **CheckPoint** — `deactivate`
- **NPC** — `setStatus`
- **Loot** — `checkWater`, `toTake`

## 6.06 · Физика и графика

Сопоставить результаты с remains-sim и импортом. Не запускать второй шаг ящиков. Проверить воду, сетку и границы рисунка.

- **Box** — `checkWater`, `run`
- **Grafon** — `drawLoc`, `dyrka`, `tileDie`
- **PhisBullet** — `checkWater`
- **Desintegr** — `step`
- **Appear** — `Appear`, `attach`, `saveOst`

## 6.07 · Оружие и магия

Сверить владельца и параметры конструкторов, взрыв и стену. Полный выстрел зависит от Weapon.shoot уровня 17.

- **WMagic** — `WMagic`
- **WPaint** — `WPaint`
- **WPunch** — `WPunch`
- **WThrow** — `WThrow`
- **Bullet** — `explLiquid`
- **Mine** — `setNull`
- **Spell** — `cast_blast`, `gwall`

## 6.08 · Общие действия персонажей

Проверить смену координат, шум, команду, статус и взаимодействие с игроком.

- **Unit** — `command`, `makeNoise`, `newPart`, `replic`, `teleport`
- **UnitPlayer** — `replic`, `showElectroBlock`
- **UnitPet** — `call`, `repair`, `setNull`
- **UnitNPC** — `setInter`
- **UnitTrigger** — `setStatus`
- **UnitDamager** — `setStatus`
- **UnitTrap** — `klac`
- **UnitDestr** — `control`

## 6.09 · Противники

Сверить инициализацию и повторный сброс по классам. Отдельно проверить анимацию и специальные действия.

- **UnitAlicorn** — `animate`, `setNull`
- **UnitAnt** — `expl`
- **UnitBat** — `setNull`
- **UnitBloat** — `setNull`
- **UnitFish** — `setNull`
- **UnitGutsy** — `setNull`
- **UnitMWall** — `expl`
- **UnitPonPon** — `setNull`
- **UnitRaider** — `setHero`, `setNull`
- **UnitRoller** — `setNull`
- **UnitScythe** — `setNull`
- **UnitSentinel** — `setNull`
- **UnitSlime** — `setNull`
- **UnitSpriteBot** — `setNull`
- **UnitThunderHead** — `setNull`, `vsos`
- **UnitTrain** — `setNull`
- **UnitTurret** — `alarma`, `setNull`
- **UnitVortex** — `setNull`
- **UnitZombie** — `animate`, `quake`, `setNull`, `setSuper`

## 6.10 · Боссы

Сравнить сброс, телепортацию и тряску камеры. Повторить после подключения Unit.step.

- **UnitBossAlicorn** — `setNull`, `teleport`
- **UnitBossDron** — `setNull`
- **UnitBossEncl** — `setNull`
- **UnitBossNecr** — `setNull`
- **UnitBossRaider** — `quake`, `setNull`
- **UnitBossUltra** — `setNull`
