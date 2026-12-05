// 回放渲染器：不依赖 Vue 与 Tauri（ADR-0019）。BAAA 的比赛记录页与开发预览页均通过此入口调用。

export { coverMap, loadCoverMap, TerrainClass, type CoverMap, type RawCoverGrid } from "./cover";
export { EffectLayer, FLASH_SECONDS, IMPACT_SECONDS, NUCLEAR_SECONDS, PULSE_SECONDS } from "./effects";
export { layoutBadgeGroups, layoutZoneTags, rectsIntersect, type BadgeCandidate, type LabelRect, type PlacedCell, type PlacedGroup } from "./label-layout";
export {
  modelScale, modelSpecs, projectileKinds, projectileModelKinds, unitModel, unitModelKinds,
  type ModelKind, type ModelSpec, type ProjectileKind, type UnitModel,
} from "./models";
export {
  extractBareEarthGrid, extractBuildingGroundRecords, findMap, loadMapIndex, loadReplayMap, matchZones,
  type BuildingGroundRecord, type MapEntry, type MapInfo, type MapObjective, type ReplayMap,
} from "./maps";
export { ObjectiveLayer, type ZoneOwner, type ZoneShape } from "./objectives";
export { clock, MatchPlayback, type MatchLayers, type MatchOptions } from "./playback";
export { ProjectileLayer, projectileStyle } from "./projectiles";
export {
  flightAt, heading, isRadarActiveAt, lastBreak, lowerBound, prepareScene, radarStatusAt, sampleTrack, shotFlight, unitPhase, WRECK_SECONDS,
  type Flight, type Point3, type RadarLiveState, type ReplayScene, type SceneAmmo, type SceneFile, type SceneMissile, type SceneShot, type SceneUnit, type UnitPhase,
} from "./scene";
export { computePinchStep, MAX_TILT, MIN_TILT, perspectiveClipPlanes, ReplayStage, type Projection } from "./stage";
export { computeReliefTransform, glbTerrain, heightfieldTerrain, type Bounds, type BuildingBox, type BuildingFootprint, type BuildingTemplate, type ReplayTerrain } from "./terrain";
export { assignPlayerStyles, briefingTheme, playerLabels, replayThemes, satelliteTheme, thermalTheme, type PlayerStyle, type ReplayTheme, type ReplayThemeStyle } from "./theme";
export { smoothTrack } from "./tracks";
export { appendTrail, TrailLayer } from "./trails";
export { isAirborneType, maxSpeedOf, modelKindOf, UnitType, type UnitVariant } from "./unit-kinds";
export { UnitLayer, type UnitDraw } from "./unit-layer";
export { FOW_CONFIG, metersFromWorldUnits, unitSpecById, unitSpecsTable, worldUnitsFromMeters, type FowGameConfig, type UnitGameSpec } from "./unit-specs";
export { PAUSE_ICON_SVG, PLAY_ICON_SVG, setPlayIcon } from "./video-preview";
export { loadReplayPrefs, ReplayViewer, saveReplayPrefs, type ReplayPrefs, type UnitCard, type ViewerLayers, type ViewerOptions, type ViewerPalette, type ViewName } from "./viewer";
export {
  DEFAULT_VISIBILITY_RULES, estimateTeamVisibility, forestOpticalIntegral, hasLineOfSight,
  type TeamSide, type UnitOpticsSpec, type UnitVisibility, type VisibilityCatalog, type VisibilityRules, type VisibilityTerrain,
} from "./visibility";
export { VisionOverlay, type RadarOverlaySummary, type VisionMode, type VisionSpottingSummary } from "./vision-overlay";
