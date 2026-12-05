import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';
import ts from 'typescript';

async function moduleFrom(file) {
  const source = await readFile(new URL('../src/main/' + file, import.meta.url), 'utf8');
  const { outputText } = ts.transpileModule(source, {compilerOptions:{module:ts.ModuleKind.ESNext,target:ts.ScriptTarget.ES2022}});
  return import('data:text/javascript;base64,' + Buffer.from(outputText).toString('base64'));
}
const { treemap, teamColumns } = await moduleFrom('treemap-layout.ts');
const { unitScatter, returnLine, scoreLogTicks } = await moduleFrom('unit-scatter.ts');

test('unit scatter counts each deployment in the filtered mean and merges exact overlaps', () => {
  const sample = (cost, destructionScore, refunded=false) => ({cost, destructionScore, refunded});
  const player = (id, team, name, count, refunded, scoredDeployments) => ({
    id, team, units:[{unitName:name, count, refunded, scoredDeployments}],
  });
  const players = [player(1,'alpha','A',4,1,[sample(100,0),sample(100,0,true),sample(null,400)]),
    player(2,'bravo','B',2,0,[sample(100,0),sample(0,200)])];
  const all = unitScatter(players, () => true, true, true);
  assert.deepEqual([all.eligible,all.plotted,all.average], [6,4,50]);
  assert.deepEqual([all.totalScore, all.totalCost, all.returnRate], [200, 300, 2/3]);
  assert.deepEqual(all.points.map(p=>[p.cost,p.score,p.count,p.team]), [[0,200,1,'bravo'],[100,0,3,'mixed']]);
  const filtered = unitScatter(players, unit => unit.unitName === 'A', false, true);
  assert.deepEqual([filtered.eligible,filtered.plotted,filtered.average], [3,1,0]);
  assert.equal(filtered.returnRate,0);
  assert.equal(unitScatter([player(3,'alpha','C',1,0,[sample(0,100)])], () => true, true, false).returnRate,null);
  assert.equal(unitScatter(players, () => false, true, false).average,null);
  const positive = unitScatter(players, () => true, true, false);
  assert.deepEqual([positive.plotted,positive.excludedZero,positive.missing,positive.totalCost], [1,3,2,0]);
  assert.equal([...positive.points[0].units.values()][0].playerId,2);
  const mixed = player(3,'alpha','C',3,1,[sample(80,0),sample(30,20),sample(50,300,true)]);
  const paid = unitScatter([mixed], () => true, false, false);
  assert.deepEqual([paid.plotted,paid.excludedZero,paid.missing,paid.returnRate], [1,1,0,20/30]);
});

test('report colors follow the complete roster and prioritize the local player across perspectives', async () => {
  const { reportPlayerSlots } = await moduleFrom('../shared/report-player-colors.ts');
  const roster = [
    {id:12,team:'bravo'},{id:9,team:'alpha'},{id:5,team:'bravo'},
    {id:7,team:'alpha'},{id:4,team:'bravo'},{id:99,team:'spectators'},
  ];
  const slots = reportPlayerSlots(roster,5,'alpha');
  assert.deepEqual([...slots], [[4,'ally1'],[5,'self'],[7,'enemy1'],[9,'enemy2'],[12,'ally2']]);
  assert.deepEqual(reportPlayerSlots(roster.toReversed(),5,'bravo'),slots);
  assert.equal(reportPlayerSlots(roster,null,'bravo').get(5),'ally2');
  assert.equal(reportPlayerSlots(roster,null,null).get(5),'enemy2');
});

test('replay and report share player slots even with extra players, a different observer or no report', async () => {
  const { reportPalette, reportPlayerDefaults } = await moduleFrom('../shared/report-player-colors.ts');
  const roster = [{id:6,team:'alpha'},{id:7,team:'bravo'},{id:12,team:'bravo'}];
  const scene = [{id:1,team:'bravo'}, ...roster.toReversed()];
  const teams = {alpha:'#111111',bravo:'#222222'};
  const custom = {self:'#999999',...reportPlayerDefaults};
  const palette = reportPalette(roster,7,'alpha',custom,teams);
  const report = palette.stylesFor(roster), replay = palette.stylesFor(scene);
  for (const [id,style] of report) assert.deepEqual(replay.get(id),style);
  assert.equal(replay.get(1).color,custom.ally2);
  assert.equal(replay.get(7).label,'本机');
  const standard = reportPalette(roster,7,'alpha',null,teams).stylesFor(scene);
  assert.deepEqual(standard.get(7),{role:'self',label:'Bravo',color:teams.bravo});
  const offline = reportPalette([],null,'bravo',custom,teams).stylesFor(scene);
  assert.equal(offline.get(1).color,custom.ally1);
  assert.equal(offline.get(6).color,custom.enemy1);
  assert.ok([...offline.values()].every(p=>p.role!=='self'));
});

test('log scale includes the origin and draws the return ratio in original point units', () => {
  assert.deepEqual(scoreLogTicks(0),[0,1]);
  assert.deepEqual(scoreLogTicks(495),[0,1,5,10,50,100,500]);
  assert.deepEqual(returnLine(0.5,300,false), [[0,0],[300,150]]);
  for (const slope of [0,0.5,2]) {
    const coords = returnLine(slope,300,true);
    assert.deepEqual(coords[0],[0,0]);
    assert.deepEqual(coords.at(-1),[Math.log10(301),Math.log10(1+300*slope)]);
    for (const [x,y] of coords) assert.ok(Math.abs(10**y-1 - slope*(10**x-1)) < 1e-10);
  }
});
const { playerAverages, preferredModels, leadingPreference, calibratedAxes, combatAxes, preferenceAxes,
  axisRatio, referenceValue, writeRadarAxis, upgradeRadarBaselines } = await moduleFrom('../shared/player-analysis.ts');

test('treemap partitions wide and narrow plots with exact, disjoint tile areas', () => {
  const items = [21, 7, 1, 4, 0, 6].map(value => ({value}));
  for (const [width,height] of [[770,300],[170,320]]) {
    const boxes = treemap(items,width,height);
    assert.equal(boxes.length,5);
    for (const [i, {item,rect:r}] of boxes.entries()) {
      assert.ok(Math.abs(r.width*r.height - width*height*item.value/39) < 1e-7);
      for (const {rect:b} of boxes.slice(i+1)) {
        assert.ok(Math.min(r.x+r.width,b.x+b.width) - Math.max(r.x,b.x) < 1e-8 ||
          Math.min(r.y+r.height,b.y+b.height) - Math.max(r.y,b.y) < 1e-8);
      }
    }
  }
});

test('team columns keep the perspective team left even on a narrow plot or with a smaller score', () => {
  const sides = [{id:'bravo',value:12},{id:'alpha',value:36}];
  for (const width of [180,900]) {
    const [own,opponent] = teamColumns(sides,width,300);
    assert.equal(own.item.id,'bravo');
    assert.deepEqual(own.rect,{x:0,y:0,width:width/4,height:300});
    assert.deepEqual(opponent.rect,{x:width/4,y:0,width:3*width/4,height:300});
  }
  assert.deepEqual(teamColumns([{value:0}],200,100),[]);
});

test('radars average each player-game rate and omit ineligible games', () => {
  const model = {id:5,name:'Scout',class:'recon'};
  const a = {mode:'ranked',team:'alpha', durationSecs:600, performance:{kills:8,losses:2,objectives:1,spawnedScore:2000},
    composition:[{class:'recon',count:2,value:90},{class:'supply',count:2,value:200}],opening:[],deployedUnits:[model],modelValues:{5:90}};
  const b = {...a,team:'bravo',durationSecs:1800,performance:{kills:4,losses:0,objectives:3,spawnedScore:10200},
    composition:[{class:'infantry',count:8,value:60}],opening:[model],modelValues:{5:60}};
  const fights = [...Array(20).fill({...a,mode:'custom'}), {...b,mode:'pve'}, {...a,mode:'unknown'}, a,b,{...a,team:'spectators'}, {...a,composition:[],opening:null,deployedUnits:[],modelValues:null}];
  const result = playerAverages(fights);
  assert.equal(result.games,2);
  assert.deepEqual(result.combat,[6,2,75,270]);
  assert.equal(result.efficiencyGames,2);
  const missing = {...a,performance:{...a.performance,spawnedScore:null}};
  const partial = playerAverages([a,missing,{...b,durationSecs:0}]);
  assert.equal(partial.games,3);
  assert.equal(partial.efficiencyGames,1);
  assert.equal(partial.combat[3],200);
  assert.equal(playerAverages([missing]).combat[3],null);
  assert.equal(playerAverages([{...a,performance:{...a.performance,spawnedScore:0}}]).combat[3],0);
  assert.deepEqual(result.preferences,[50,50,0,0,0,0,0,0]);
  assert.equal(preferredModels(fights,true).samples,2);
  assert.equal(preferredModels(fights,true).top[0].games,1);
  assert.equal(preferredModels(fights,false).top[0].games,2);
});

test('radar weights gross value, excludes transport and skips unknown values', () => {
  const fight = {mode:'ranked',team:'alpha',performance:null,
    composition:[{class:'jet',count:1,value:300},{class:'infantry',count:6,value:100},{class:'transport',count:9,value:900}]};
  const unknown={...fight,composition:[{class:'jet',count:40,value:null}]};
  const result=playerAverages([fight,unknown]);
  assert.equal(result.preferenceGames,1);
  assert.deepEqual(result.preferences,[0,25,0,0,0,0,0,75]);
});

test('model details merge variants without mutating source records or losing timing', async () => {
  const { deploymentModels } = await moduleFrom('deployment-models.ts');
  const first = {unitId:5,unitName:'Scout',variantKey:'one',count:2,kills:1,dead:1,refunded:0,
    deployedScore:80,lossValue:40,value:80,damage:36.5,transferred:1,firstSpawnSecs:null,lastSpawnSecs:null,
    metrics:{supply:17,buildings:1,airdropped:0}};
  const other = {...first, variantKey:'two',count:1,refunded:1,firstSpawnSecs:0,lastSpawnSecs:73};
  const rows = deploymentModels([first,other,{...other,unitName:'Scout B'}]);
  assert.equal(rows.size,2);
  const merged = [...rows.values()][0];
  assert.deepEqual([merged.count,merged.kills,merged.refunded,merged.deployedScore,merged.damage,merged.metrics.supply], [3,2,1,160,73,34]);
  assert.equal(merged.lossValue,80);
  assert.equal(merged.firstSpawnSecs,0);
  assert.equal(merged.lastSpawnSecs,73);
  assert.equal(first.metrics.supply,17);
});

test('composition and deployment detail use the same scoped units, including untimed full-match rows', async () => {
  const { scopeDeployments, deploymentModels } = await moduleFrom('deployment-models.ts');
  const tank = {unitId:1, unitName:'Tank', class:'tank', count:2, deployedScore:100, lossValue:50, damage:7};
  const players = [{id:1, units:[tank, {...tank,class:'other'}]}, {id:2, units:[]}];
  const match = unit => unit.class === 'tank';
  const whole = scopeDeployments(players, null, match);
  assert.deepEqual(whole[0].composition, [{class:'tank', value:100, lossValue:50, damage:7, count:2}]);
  const sortie = {player:1, class:'tank', unitId:1, unitName:'Tank', cost:50, kills:1, damage:2, refunded:false,
    transferredTo:2, spawnSecs:30, deathSecs:80, metrics:{supply:10}};
  const scoped = scopeDeployments(players, [sortie, {...sortie, refunded:true, damage:3}], match);
  assert.deepEqual(scoped[0].composition, [{class:'tank', value:100, lossValue:50, damage:5, count:2}]);
  assert.deepEqual(scoped[1].composition, []);
  const [detail] = deploymentModels(scoped[0].units).values();
  assert.deepEqual([detail.value, detail.refunded, detail.transferred, detail.damage, detail.metrics.supply], [50,1,2,5,20]);
  assert.deepEqual(scopeDeployments(players, [], match)[0].units, []);
});

test('effectiveness uses calibrated ranges while preferences keep independent reference shares', () => {
  assert.deepEqual(combatAxes.map(a=>[a.low,a.base]),[[18.373348873348874,53.42715617715621],[1.0,4.5],[24.73877775335822,61.51584492988853],[199.09448818897638,305.7284220209258]]);
  assert.ok(preferenceAxes.every(axis => axis.low >= 0 && axis.median >= axis.low && axis.median < axis.base));
  const infantry = preferenceAxes.find(axis => axis.key === 'infantry');
  assert.ok(infantry.low > 0);
  assert.equal(axisRatio(infantry,infantry.low),0);
  assert.equal(referenceValue(calibratedAxes([infantry],{'infantry.valueReference':0})[0]),infantry.median);
  assert.deepEqual(combatAxes.map(referenceValue),[35.5,2.2283720930232653,44.5933109347034,247.1240661756352]);
  assert.deepEqual(preferenceAxes.map(referenceValue),preferenceAxes.map(a=>a.median));
  for(const axis of combatAxes) {
    assert.equal(axisRatio(axis,axis.low-1),0);
    assert.equal(axisRatio(axis,axis.low),0);
    assert.equal(axisRatio(axis,referenceValue(axis)),.5);
    assert.equal(axisRatio(axis,axis.base),1);
    assert.ok(Math.abs(axisRatio(axis,axis.base+(axis.base-axis.median))-1.5) < 1e-12);
  }
  const saved = {kills:48.25,'kills.low':5,'kills.high':45,'objectives.low':6,'survival.high':101,
    'efficiency.high':Infinity,recon:15.5,jet:0};
  const calibrated = calibratedAxes(combatAxes,saved);
  assert.deepEqual(calibrated.map(a=>[a.low,a.base]),[[5,45],...combatAxes.slice(1).map(a=>[a.low,a.base])]);
  assert.equal(referenceValue(calibrated[0]),25);
  const recon = preferenceAxes[0];
  assert.deepEqual([recon.low, recon.median, recon.base], [4.89690198622153, 11.58972355293363, 17.94029415598852]);
  assert.equal(referenceValue(calibratedAxes(preferenceAxes,saved)[0]),recon.median);
  const custom = calibratedAxes(preferenceAxes,{'recon.valueReference':recon.low})[0];
  assert.equal(referenceValue(custom),recon.low);
  assert.equal(custom.base,recon.base);
  assert.equal(axisRatio(custom,custom.base),1);

});

test('all eight preference references share a radius and player values follow both halves of the scale', () => {
  const near = (a,b) => assert.ok(Math.abs(a-b) < 1e-12, `${a} != ${b}`);
  for (const axis of preferenceAxes) {
    const {low, median, base} = axis;
    assert.equal(axisRatio(axis,median),0.5);
    if (low < median) {
      assert.equal(axisRatio(axis,low),0);
      near(axisRatio(axis,(low+median)/2),0.25);
    }
    near(axisRatio(axis,(median+base)/2),0.75);
    assert.equal(axisRatio(axis,base),1);
    near(axisRatio(axis,base+(base-median)),1.5);
  }
  const [recon] = preferenceAxes;
  for (const reference of [recon.low, 10, recon.base]) {
    const [custom] = calibratedAxes([recon],{'recon.valueReference':reference});
    assert.equal(axisRatio(custom,reference),0.5);
    assert.ok(axisRatio(custom,reference-1) < 0.5);
    assert.ok(axisRatio(custom,reference+1) > 0.5);
    assert.ok(Number.isFinite(axisRatio(custom,100)));
  }
});

test('independent reference and high values round-trip and apply to the preference badge', () => {
  const settings = { other: 7 };
  const recon = preferenceAxes[0];
  writeRadarAxis(settings, recon, { ...recon, median: 12, base: 21 });
  const custom = calibratedAxes(preferenceAxes, settings);
  assert.deepEqual([custom[0].median, custom[0].base], [12,21]);
  assert.equal(leadingPreference({games:1, percents:{recon:21}}, custom), null);
  assert.equal(leadingPreference({games:1, percents:{recon:22}}, custom).threshold, 21);
  const kills = combatAxes[0];
  writeRadarAxis(settings, kills, { ...kills, base: 61 });
  assert.equal(calibratedAxes([kills], settings)[0].median, kills.median);
  writeRadarAxis(settings, kills, { ...kills, low:5, median:29, base:55 });
  assert.equal(calibratedAxes([kills], settings)[0].median, 29);
  writeRadarAxis(settings, recon, recon);
  writeRadarAxis(settings, kills, kills);
  assert.deepEqual(settings, {other:7});
});

test('untouched installations and stored old defaults inherit the current calibration field by field', () => {
  const defaults = [...combatAxes, ...preferenceAxes];
  const legacy = {
    'kills.low':10, 'kills.high':50, 'objectives.low':1, 'objectives.high':3,
    'survival.low':30, 'survival.high':70, 'efficiency.low':200, 'efficiency.high':340,
    'recon.valueReference':12.195121951219512, 'infantry.valueReference':15.5477,
    'ifv.valueReference':2.9499, 'tank.valueReference':11.6152, 'artillery.valueReference':5.8257,
    'airDefense.valueReference':10.0321, 'helicopter.valueReference':9.2865, 'jet.valueReference':22.7790,
  };
  for (const settings of [{}, legacy]) {
    assert.deepEqual(calibratedAxes(defaults, upgradeRadarBaselines(settings)), defaults);
  }
  const mixed = { ...legacy, 'kills.high':65, 'recon.valueReference':14, recon:33 };
  const updated = upgradeRadarBaselines(mixed);
  assert.deepEqual(updated, {calibrationVersion:2, 'kills.high':65, 'recon.valueReference':14, recon:33});
  assert.equal(calibratedAxes(combatAxes, updated)[0].low, combatAxes[0].low);
  assert.equal(calibratedAxes(preferenceAxes, updated)[0].base, preferenceAxes[0].base);
  assert.equal(mixed['kills.low'], 10);
});

test('valid legacy overrides outside the new range survive upgrade and unrelated saves', () => {
  const legacy = {'recon.valueReference':20, 'tank.valueReference':2, 'kills.high':15, 'efficiency.low':330};
  const saved = upgradeRadarBaselines(legacy);
  const axes = [...combatAxes, ...preferenceAxes];
  const effective = calibratedAxes(axes, saved);
  const ranges = Object.fromEntries(effective.map(a => [a.key, [a.low,a.median,a.base]]));
  assert.deepEqual(ranges.recon, [preferenceAxes[0].low,20,22.86665379991257]);
  assert.deepEqual(ranges.tank, [0,2,preferenceAxes.find(a=>a.key==='tank').base]);
  assert.deepEqual(ranges.kills, [10,12.5,15]);
  assert.deepEqual(ranges.efficiency, [330,335,340]);
  for (const [i, axis] of axes.entries()) writeRadarAxis(saved, axis, effective[i]);
  assert.deepEqual(calibratedAxes(axes, upgradeRadarBaselines(JSON.parse(JSON.stringify(saved)))), effective);
  for (const axis of axes) writeRadarAxis(saved, axis, axis);
  assert.deepEqual(saved, {calibrationVersion:2});
});

test('each of the twelve custom lows persists, resets independently, and can equal a previous default', () => {
  const axes = [...combatAxes, ...preferenceAxes];
  const settings = upgradeRadarBaselines({});
  const custom = axes.map(a => ({...a, low:a.key === 'kills' ? 10 : a.low + 0.25}));
  custom.forEach((draft,i) => writeRadarAxis(settings, axes[i], draft));
  const reopened = upgradeRadarBaselines(JSON.parse(JSON.stringify(settings)));
  assert.deepEqual(calibratedAxes(axes, reopened), custom);
  assert.ok(custom.every(a => axisRatio(a, a.low) === 0));
  writeRadarAxis(reopened, axes[4], axes[4]);
  assert.equal(reopened['recon.valueLow'], undefined);
  assert.deepEqual(calibratedAxes(axes, reopened), custom.with(4, axes[4]));
  const recon = axes[4];
  writeRadarAxis(reopened, recon, {...recon, median:12.195121951219512});
  assert.equal(calibratedAxes([recon], upgradeRadarBaselines(reopened))[0].median, 12.195121951219512);
});

test('only shares strictly above their default high qualify, with ties resolved in axis order', () => {
  const [recon, infantry, ifv] = preferenceAxes;
  const top = percents => leadingPreference({games:1, percents});
  for (const axis of preferenceAxes) {
    assert.equal(top({[axis.key]:axis.base - 0.0001}),null);
    assert.equal(top({[axis.key]:axis.base}),null);
    assert.equal(top({[axis.key]:axis.base + 0.0001}).symbol,axis.symbol);
  }
  assert.equal(top({recon:recon.base*1.5, infantry:infantry.base*1.5}).symbol,recon.symbol);
  assert.equal(top({recon:recon.base*1.1, ifv:ifv.base*1.8}).symbol,ifv.symbol);
  assert.equal(leadingPreference({games:0,percents:{recon:99}}),null);
});

test('model preferences rank gross value across the latest 20 ranked games and preserve opening frequency', () => {
  const units = Array.from({length:7}, (_,id)=>({id,name:String(id),class:'recon'}));
  const a = {mode:'ranked',team:'alpha',deployedUnits:units,modelValues:Object.fromEntries(units.map(u=>[u.id,100-u.id])),opening:[units[6],units[6]]};
  const b = {...a,deployedUnits:[units[6]],modelValues:{6:900},opening:[units[6]]};
  const missing = {...a,modelValues:null,opening:null};
  const fights = [{...b,mode:'custom'},a,b,...Array(17).fill(missing),{...a,modelValues:{},opening:[]},
    {...a,modelValues:{5:10000}}];
  const full = preferredModels(fights,false);
  assert.equal(full.samples,3);
  assert.deepEqual(full.top.map(x=>x.unit.id),[6,0,1,2,3]);
  assert.equal(full.top[0].score,994);
  assert.equal(full.totalScore,1579);
  const opening = preferredModels(fights,true);
  assert.equal(opening.samples,3);
  assert.equal(opening.top[0].games,2);
});
