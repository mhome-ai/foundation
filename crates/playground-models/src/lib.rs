mod blaster;
mod camera_media;
mod camera_model;
mod settings;
mod video_zones;
pub use camera_media::{is_runtime_media_capability, CAMERA_MEDIA_V1};
pub use camera_model::CAMERA_V1;
mod energy_models;
pub use energy_models::{ENERGY_MANAGER_V1, ENERGY_TARIFF_V1, EV_CHARGER_V1};
mod kitchen_models;
pub use kitchen_models::{
    COOKTOP_V1, DISHWASHER_V1, MICROWAVE_V1, OVEN_V1, PET_FEEDER_V1, PET_LITTER_BOX_V1,
    REFRIGERATOR_V1,
};
mod water_models;
pub use water_models::{PUMP_V1, VALVE_V1, WATER_HEATER_V1, WATER_TANK_V1};
mod robot_models;
pub use robot_models::VACUUM_V1;
mod basic_models;
pub use basic_models::{CONTROL_PANEL_V1, SENSOR_STATION_V1};
mod media_controls;
mod media_targets;
pub use media_targets::{APP_OBSERVER_V1, CHANNEL_REMOTE_V1, TV_V1};
mod laundry_models;
mod legacy_validation;
mod light_color;
pub use laundry_models::{DRYER_V1, WASHER_DRYER_V1, WASHER_V1};
mod humidistat_model;
pub use humidistat_model::HUMIDISTAT_V1;
mod chime_model;
pub use chime_model::CHIME_V1;
mod alarm_models;
pub use alarm_models::{DEVICE_ALARM_V1, SECURITY_SYSTEM_V1, SIREN_V1};

use anyhow::{anyhow, ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

pub const SPEAKER_MEDIA_BROADCAST_V1: &str = "playground.speaker.media-broadcast.v1";
pub const LIGHT_RGB_DIMMER_V1: &str = "playground.light.rgb-dimmer.v1";
pub const PLUG_ENERGY_V1: &str = "playground.plug.energy.v1";
pub const COVER_SHADE_V1: &str = "playground.cover.shade.v1";
pub const COVER_GARAGE_DOOR_V1: &str = "playground.cover.garage-door.v1";
pub const BLASTER_V1: &str = "playground.remote.blaster.v1";
pub const LOCK_CONFIGURABLE_V1: &str = "playground.lock.configurable.v1";
pub const LOCK_DEADBOLT_V1: &str = "playground.lock.deadbolt.v1";
pub const CONTACT_SENSOR_V1: &str = "playground.sensor.contact.v1";
pub const MOTION_SENSOR_V1: &str = "playground.sensor.motion.v1";
pub const ILLUMINANCE_SENSOR_V1: &str = "playground.sensor.illuminance.v1";
pub const PRESENCE_SENSOR_V1: &str = "playground.sensor.presence.v1";
pub const LEAK_SENSOR_V1: &str = "playground.sensor.leak.v1";
pub const AIR_MONITOR_V1: &str = "playground.sensor.air-monitor.v1";
pub const SMOKE_CO_ALARM_V1: &str = "playground.alarm.smoke-co.v1";
pub const THERMOSTAT_FAN_V1: &str = "playground.thermostat.fan.v1";
pub const FAN_PURIFIER_V1: &str = "playground.fan.air-purifier.v1";
pub const BUTTON_SCENE_V1: &str = "playground.button.scene.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInstance {
    pub id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "modelId")]
    pub model_id: String,
    #[serde(default)]
    pub attributes: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandHistoryEntry {
    pub id: i64,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    pub capability: String,
    pub request: Value,
    pub response: Value,
    pub status: String,
    #[serde(rename = "createdAt")]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeviceSnapshot {
    pub id: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
    #[serde(rename = "modelId")]
    pub model_id: String,
    pub capabilities: Vec<String>,
    pub attributes: Map<String, Value>,
    #[serde(rename = "capabilityData")]
    pub capability_data: Map<String, Value>,
    #[serde(rename = "commandHistory")]
    pub command_history: Vec<CommandHistoryEntry>,
}

#[derive(Debug, Clone)]
pub struct CommandEvent {
    pub capability: String,
    pub payload: Value,
}

#[derive(Debug, Clone)]
pub struct CommandOutcome {
    pub response: Value,
    pub events: Vec<CommandEvent>,
}

impl CommandOutcome {
    pub fn no_response() -> Self {
        Self {
            response: Value::Null,
            events: Vec::new(),
        }
    }

    pub fn with_event(capability: impl Into<String>, payload: Value) -> Self {
        Self {
            response: Value::Null,
            events: vec![CommandEvent {
                capability: capability.into(),
                payload,
            }],
        }
    }
}

pub fn known_model_ids() -> &'static [&'static str] {
    &[
        CAMERA_V1,
        CAMERA_MEDIA_V1,
        EV_CHARGER_V1,
        ENERGY_MANAGER_V1,
        ENERGY_TARIFF_V1,
        DISHWASHER_V1,
        REFRIGERATOR_V1,
        OVEN_V1,
        MICROWAVE_V1,
        COOKTOP_V1,
        PET_FEEDER_V1,
        PET_LITTER_BOX_V1,
        VALVE_V1,
        PUMP_V1,
        WATER_TANK_V1,
        WATER_HEATER_V1,
        VACUUM_V1,
        SENSOR_STATION_V1,
        CONTROL_PANEL_V1,
        TV_V1,
        CHANNEL_REMOTE_V1,
        APP_OBSERVER_V1,
        WASHER_V1,
        DRYER_V1,
        WASHER_DRYER_V1,
        HUMIDISTAT_V1,
        CHIME_V1,
        DEVICE_ALARM_V1,
        SIREN_V1,
        SECURITY_SYSTEM_V1,
        LIGHT_RGB_DIMMER_V1,
        PLUG_ENERGY_V1,
        COVER_SHADE_V1,
        COVER_GARAGE_DOOR_V1,
        BLASTER_V1,
        LOCK_CONFIGURABLE_V1,
        LOCK_DEADBOLT_V1,
        CONTACT_SENSOR_V1,
        MOTION_SENSOR_V1,
        ILLUMINANCE_SENSOR_V1,
        PRESENCE_SENSOR_V1,
        LEAK_SENSOR_V1,
        AIR_MONITOR_V1,
        SMOKE_CO_ALARM_V1,
        THERMOSTAT_FAN_V1,
        FAN_PURIFIER_V1,
        SPEAKER_MEDIA_BROADCAST_V1,
        BUTTON_SCENE_V1,
    ]
}

pub fn ensure_known_model(model_id: &str) -> Result<()> {
    if known_model_ids().contains(&model_id) {
        Ok(())
    } else {
        Err(anyhow!("unknown playground modelId: {}", model_id))
    }
}

pub fn default_attributes(model_id: &str) -> Result<Map<String, Value>> {
    if model_id == CAMERA_MEDIA_V1 {
        return Ok(camera_media::defaults());
    }
    if model_id == CAMERA_V1 {
        return Ok(camera_model::defaults());
    }
    if energy_models::supported(model_id) {
        return Ok(energy_models::defaults(model_id));
    }
    if kitchen_models::supported(model_id) {
        return Ok(kitchen_models::defaults(model_id));
    }
    if water_models::supported(model_id) {
        return Ok(water_models::defaults(model_id));
    }
    if robot_models::supported(model_id) {
        return Ok(robot_models::defaults());
    }
    if basic_models::supported(model_id) {
        return Ok(basic_models::defaults(model_id));
    }
    if media_targets::supported(model_id) {
        return Ok(media_targets::defaults(model_id));
    }
    if laundry_models::supported(model_id) {
        return Ok(laundry_models::defaults(model_id));
    }
    if model_id == HUMIDISTAT_V1 {
        return Ok(humidistat_model::defaults());
    }
    if model_id == CHIME_V1 {
        return Ok(chime_model::defaults());
    }
    if let Some(value) = alarm_models::defaults(model_id) {
        return Ok(value);
    }
    match model_id {
        BLASTER_V1 => blaster::defaults(),
        LOCK_CONFIGURABLE_V1 => {
            let mut attrs = default_attributes(LOCK_DEADBOLT_V1)?;
            attrs.extend(object_map(json!({
                "remoteOperationState":"enabled","oneTouchLocking":"enabled","privacyButton":"disabled",
                "insideStatusLight":"enabled","operatingMode":"normal","operationLightMode":"allEvents",
                "lastLockAlarm":{"alarm":"doorAjar"}
            }))?);
            attrs.insert(
                "lastOperation".into(),
                json!({"operation":"lock","result":"succeeded","source":"manual"}),
            );
            Ok(attrs)
        }
        LIGHT_RGB_DIMMER_V1 => object_map(json!({
            "online": true,
            "on": false,
            "brightness": 55,
            "startup":{"onOffBehavior":"restore","brightnessMode":"restore","colorTemperatureMode":"restore"},
            "preset":null,
            "effect":{"state":"inactive","effect":null},
            "turnOn": {"turnOnBrightnessMode":"deviceDefault",
                "fadeInDuration":{"_type":"Duration","unit":"sec","value":0},
                "fadeOutDuration":{"_type":"Duration","unit":"sec","value":0}},
            "colorTemperature": 3200,
            "minColorTemperature": 2200,
            "maxColorTemperature": 6500,
            "colorHue": 35,
            "colorSaturation": 70,
            "power": 6.4,
            "importedEnergy": 1.8
        })),
        PLUG_ENERGY_V1 => object_map(json!({
            "startup":{"onOffBehavior":"restore"},
            "online": true,
            "on": false,
            "power": 0,
            "reactivePower": 0,
            "apparentPower": 0,
            "importedEnergy": 1.2
        })),
        COVER_SHADE_V1 => object_map(json!({
            "online": true,
            "coverState": "closed",
            "coverMotionState": "stopped",
            "coverPosition": 0,
            "coverTarget": null,
            "coverRemaining": null,
            "coverErrors": [],
            "coverDeviceType": "shade",
            "canSetPosition": true,
            "canGetPosition": true
        })),
        COVER_GARAGE_DOOR_V1 => object_map(json!({
            "online": true,
            "coverState": "closed",
            "coverMotionState": "stopped",
            "coverPosition": 0,
            "coverTarget": null,
            "coverRemaining": null,
            "coverErrors": [],
            "coverDeviceType": "garageDoor",
            "canSetPosition": true,
            "canGetPosition": true,
            "contactState": "closed"
        })),
        LOCK_DEADBOLT_V1 => object_map(json!({
            "online": true,
            "lockState": "locked",
            "lockSoundVolume":"low",
            "batteryLevel": 88,
            "chargingState": "notCharging"
        })),
        CONTACT_SENSOR_V1 => object_map(json!({
            "detectionSensitivity": 2,
            "online": true,
            "contactState": "closed",
            "batteryLevelState": "normal",
            "tamperState": "clear"
        })),
        MOTION_SENSOR_V1 => object_map(json!({
            "detectionSensitivity": 2,
            "online": true,
            "motionState": "noMotion",
            "holdSeconds": 30.0,
            "remainingSeconds": 0.0,
            "batteryLevel": 84,
            "chargingState": "notCharging",
            "tamperState": "clear"
        })),
        ILLUMINANCE_SENSOR_V1 => object_map(json!({
            "online": true,
            "illuminanceLux": 120,
            "batteryLevel": 86,
            "chargingState": "notCharging"
        })),
        PRESENCE_SENSOR_V1 => object_map(json!({
            "detectionSensitivity": 2,
            "online": true,
            "presenceState": "notPresent",
            "batteryLevel": 77,
            "chargingState": "notCharging"
        })),
        LEAK_SENSOR_V1 => object_map(json!({
            "detectionSensitivity": 2,
            "online": true,
            "waterState": "dry",
            "batteryLevel": 93,
            "chargingState": "notCharging",
            "tamperState": "clear"
        })),
        AIR_MONITOR_V1 => object_map(json!({
            "online": true,
            "temperature": temperature(22.4, "C"),
            "humidity": 45,
            "qualityState": "good",
            "index": 32,
            "co2": 520,
            "co2State": "low",
            "pm25": 7,
            "pm25State": "low",
            "vocPpb": 180,
            "vocState": "low",
            "batteryLevel": 100,
            "chargingState": "full"
        })),
        SMOKE_CO_ALARM_V1 => object_map(json!({
            "online": true,
            "smokeState": "clear",
            "coAlarmState": "clear",
            "coConcentration": 0,
            "coConcentrationState": "low",
            "smokeSeverity": null,
            "coSeverity": null,
            "detectorFault": "normal",
            "detectorService": "normal",
            "detectorTest": "idle",
            "detectorTestResult": null,
            "detectorMute": "unmuted",
            "smokeSensitivity": "standard",
            "batteryLevel": 96,
            "chargingState": "notCharging",
            "tamperState": "clear"
        })),
        THERMOSTAT_FAN_V1 => object_map(json!({
            "online": true,
            "temperature": temperature(22.0, "C"),
            "hvacMode": "auto",
            "presetMode": "home",
            "runningState": "idle",
            "displayTemperatureUnit":"celsius",
            "outdoorTemperature":temperature(8.0,"C"), "occupancyState":"occupied","errors":[],
            "unoccupiedHeatingSetpoint":temperature(16.0,"C"),"unoccupiedCoolingSetpoint":temperature(28.0,"C"),
            "thermostatSupportedStates": ["outdoorTemperature","occupancyState","errors","heatingLowerLimit","heatingUpperLimit","coolingLowerLimit","coolingUpperLimit","unoccupiedHeatingSetpoint","unoccupiedCoolingSetpoint","displayTemperatureUnit", "temperature", "hvacMode", "presetMode", "runningState", "coolingSetpoint", "heatingSetpoint"],
            "thermostatSupportedSettings": ["heatingLowerLimit","heatingUpperLimit","coolingLowerLimit","coolingUpperLimit","unoccupiedHeatingSetpoint","unoccupiedCoolingSetpoint","displayTemperatureUnit", "hvacMode", "presetMode", "coolingSetpoint", "heatingSetpoint"],
            "coolingSetpoint": temperature(25.0, "C"),
            "heatingSetpoint": temperature(20.0, "C"),
            "minCoolingSetpoint": temperature(18.0, "C"),
            "maxCoolingSetpoint": temperature(30.0, "C"),
            "minHeatingSetpoint": temperature(10.0, "C"),
            "maxHeatingSetpoint": temperature(26.0, "C"),
            "reportableHvacModes": ["off", "heat", "cool", "auto"],
            "selectableHvacModes": ["off", "heat", "cool", "auto"],
            "reportablePresetModes": ["home", "away", "sleep"],
            "selectablePresetModes": ["home", "away", "sleep"],
            "fanMode": "auto",
            "fanSpeed": 35,
            "reportableFanModes": ["auto", "low", "medium", "high"],
            "selectableFanModes": ["auto", "low", "medium", "high"],
            "fanWindMode": "normal",
            "reportableFanWindModes": ["normal","sleep","natural"],
            "selectableFanWindModes": ["normal","sleep","natural"],
            "fanOscillation": "off",
            "reportableFanOscillationModes": ["off","on"],
            "selectableFanOscillationModes": ["off","on"]
        })),
        FAN_PURIFIER_V1 => object_map(json!({
            "online": true,
            "on": false,
            "fanMode": "auto",
            "fanSpeed": 30,
            "reportableFanModes": ["auto", "sleep", "low", "medium", "high", "turbo"],
            "selectableFanModes": ["auto", "sleep", "low", "medium", "high", "turbo"],
            "fanWindMode": "normal",
            "reportableFanWindModes": ["normal","sleep","natural"],
            "selectableFanWindModes": ["normal","sleep","natural"],
            "fanOscillation": "off",
            "reportableFanOscillationModes": ["off","on"],
            "selectableFanOscillationModes": ["off","on"],
            "qualityState": "good",
            "index": 35,
            "pm25": 8,
            "pm25State": "low"
        })),
        SPEAKER_MEDIA_BROADCAST_V1 => object_map(json!({
            "online": true,
            "volume": 35,
            "muted": false,
            "playbackState": "stopped",
            "elapsedTime": 0,
            "totalTime": 0,
            "track": {
                "title": "",
                "artist": "",
                "album": "",
                "mediaSource": "local"
            },
            "mediaItems": [
                {
                    "providerMediaContentId": "playlist:dinner",
                    "mediaContentType": "playlist",
                    "mediaClass": "playlist",
                    "title": "Dinner Playlist",
                    "subtitle": "Warm evening music",
                    "source": "favorites",
                    "canPlay": true,
                    "canExpand": false
                },
                {
                    "providerMediaContentId": "station:news",
                    "mediaContentType": "station",
                    "mediaClass": "station",
                    "title": "Daily News",
                    "subtitle": "Live radio",
                    "source": "favorites",
                    "canPlay": true,
                    "canExpand": false
                }
            ],
            "broadcastDuration": "7s",
            "lastAudio": null,
            "lastText": null,
            "lastVolume": null,
            "lastPriority": null,
            "broadcastCount": 0
        })),
        BUTTON_SCENE_V1 => object_map(json!({
            "online": true,
            "batteryLevel": 82,
            "chargingState": "notCharging",
            "supportedPressTypes": ["single", "double", "long"],
            "lastPressType": "single"
        })),
        _ => Err(anyhow!("unknown playground modelId: {}", model_id)),
    }
}

pub fn normalize_instance(mut instance: DeviceInstance) -> Result<DeviceInstance> {
    instance.id = instance.id.trim().to_string();
    instance.display_name = instance.display_name.trim().to_string();
    instance.model_id = instance.model_id.trim().to_string();
    if instance.id.is_empty() {
        return Err(anyhow!("playground device id is required"));
    }
    if instance.display_name.is_empty() {
        return Err(anyhow!(
            "playground device {} displayName is required",
            instance.id
        ));
    }
    ensure_known_model(&instance.model_id)?;
    let mut attributes = default_attributes(&instance.model_id)?;
    ensure!(
        instance
            .attributes
            .keys()
            .all(|key| attributes.contains_key(key)),
        "Unknown initial attribute for {}",
        instance.model_id
    );
    let initial_motion = instance.model_id == MOTION_SENSOR_V1
        && instance
            .attributes
            .get("motionState")
            .is_some_and(|s| s == "motion")
        && !instance.attributes.contains_key("remainingSeconds");
    merge_object(&mut attributes, instance.attributes);
    if initial_motion {
        attributes.insert("remainingSeconds".into(), attributes["holdSeconds"].clone());
    }
    validate_attributes(&instance.model_id, &attributes)?;
    instance.attributes = attributes;
    Ok(instance)
}

pub fn capabilities(model_id: &str) -> Result<Vec<String>> {
    model_capabilities(model_id).map(with_attribute_capabilities)
}

/// Complete the Playground catalog from the same metadata relations used by its Core adapter.
pub fn with_attribute_capabilities(mut capabilities: Vec<String>) -> Vec<String> {
    for (data, consumers) in ATTRIBUTE_CAPABILITIES {
        if consumers
            .iter()
            .any(|id| capabilities.iter().any(|c| c.as_str() == *id))
            && !capabilities.iter().any(|c| c.as_str() == *data)
        {
            capabilities.push((*data).into());
        }
    }
    capabilities
}

const ATTRIBUTE_CAPABILITIES: &[(&str, &[&str])] = &[
    (
        "data.lightStartupAttributes",
        &["state.lightStartupSetting", "command.lightStartupSetting"],
    ),
    (
        "data.powerStartupAttributes",
        &["state.powerStartupSetting", "command.powerStartupSetting"],
    ),
    (
        "data.lightEffectAttributes",
        &["state.lightEffect", "command.setLightEffect"],
    ),
    (
        "data.lightPresetAttributes",
        &["state.lightPreset", "command.selectLightPreset"],
    ),
    (
        "data.contactSensorAttributes",
        &["state.contactSensorSetting", "command.contactSensorSetting"],
    ),
    (
        "data.waterDetectionAttributes",
        &[
            "state.waterDetectionSetting",
            "command.waterDetectionSetting",
        ],
    ),
    (
        "data.motionDetectionAttributes",
        &[
            "state.motionDetectionSetting",
            "command.motionDetectionSetting",
        ],
    ),
    (
        "data.presenceDetectionAttributes",
        &[
            "state.presenceDetectionSetting",
            "command.presenceDetectionSetting",
        ],
    ),
    (
        "data.lightSettingAttributes",
        &["state.lightSetting", "command.lightSetting"],
    ),
    (
        "data.lightColorAttributes",
        &["state.lightColor", "command.setLightColor"],
    ),
    (
        "data.lightBrightnessAttributes",
        &["command.setLightBrightness"],
    ),
    (
        "data.lightColorTemperatureAttributes",
        &[
            "state.lightColorTemperature",
            "command.setLightColorTemperature",
        ],
    ),
    (
        "data.humidistatAttributes",
        &[
            "state.humidistat",
            "state.humidistatSetting",
            "command.humidistatSetting",
        ],
    ),
    (
        "data.laundryAttributes",
        &[
            "state.laundry",
            "state.laundrySetting",
            "command.laundryControl",
            "command.laundrySetting",
        ],
    ),
    ("data.fanAttributes", &["state.fan", "command.setFan"]),
    (
        "data.thermostatAttributes",
        &[
            "state.thermostat",
            "state.thermostatSetting",
            "command.thermostatSetting",
            "command.setThermostatMode",
            "command.setThermostatTemperature",
        ],
    ),
    ("data.coverAttributes", &["state.cover"]),
    (
        "data.doorLockAttributes",
        &[
            "state.doorLock",
            "command.doorLock",
            "state.doorLockSetting",
        ],
    ),
    ("data.airCompositionAttributes", &["state.airComposition"]),
    ("data.airQualityAttributes", &["state.airQuality"]),
    (
        "data.smokeDetectorAttributes",
        &[
            "state.smokeDetector",
            "state.smokeDetectorSetting",
            "command.setSmokeDetectorSensitivity",
            "command.setSmokeDetectorMute",
        ],
    ),
    (
        "data.carbonMonoxideDetectorAttributes",
        &[
            "state.carbonMonoxideDetector",
            "command.setCarbonMonoxideDetectorMute",
        ],
    ),
    ("data.batteryAttributes", &["state.battery"]),
    ("data.powerAttributes", &["state.power"]),
    ("data.energyAttributes", &["state.energy"]),
    (
        "data.alarmAttributes",
        &[
            "state.alarm",
            "state.alarmSetting",
            "command.alarmControl",
            "command.alarmSetting",
        ],
    ),
    (
        "data.temperatureAlarmAttributes",
        &[
            "state.temperatureAlarm",
            "state.temperatureAlarmSetting",
            "command.temperatureAlarmSetting",
        ],
    ),
    (
        "data.electricalProtectionAttributes",
        &[
            "state.electricalProtection",
            "state.electricalProtectionSetting",
            "command.electricalProtectionSetting",
            "command.electricalProtectionControl",
        ],
    ),
    (
        "data.electricalProtectionControlAttributes",
        &["command.electricalProtectionControl"],
    ),
    (
        "data.rainDetectionAttributes",
        &["state.rainDetectionSetting", "command.rainDetectionSetting"],
    ),
    (
        "data.freezeDetectionAttributes",
        &[
            "state.freezeDetectionSetting",
            "command.freezeDetectionSetting",
        ],
    ),
    ("data.alarmControlAttributes", &["command.alarmControl"]),
    (
        "data.sirenAttributes",
        &[
            "state.siren",
            "command.sirenControl",
            "state.sirenSetting",
            "command.sirenSetting",
        ],
    ),
    (
        "data.securitySystemAttributes",
        &["state.securitySystem", "command.securitySystemControl"],
    ),
    (
        "data.securitySystemCommandAttributes",
        &["command.securitySystemControl"],
    ),
    ("data.buttonAttributes", &["event.buttonPress"]),
    (
        "data.chimeAttributes",
        &[
            "event.chime",
            "state.chimeSetting",
            "command.chimeControl",
            "command.chimeSetting",
        ],
    ),
    (
        "data.mediaAttributes",
        &["command.playMedia", "command.controlMediaPlayback"],
    ),
    ("data.broadcastAttributes", &["command.broadcast"]),
];

fn model_capabilities(model_id: &str) -> Result<Vec<String>> {
    if model_id == CAMERA_MEDIA_V1 {
        return Ok(camera_media::capabilities());
    }
    if model_id == CAMERA_V1 {
        return Ok(camera_model::capabilities());
    }
    if energy_models::supported(model_id) {
        return Ok(energy_models::capabilities(model_id));
    }
    if kitchen_models::supported(model_id) {
        return Ok(kitchen_models::capabilities(model_id));
    }
    if water_models::supported(model_id) {
        return Ok(water_models::capabilities(model_id));
    }
    if robot_models::supported(model_id) {
        return Ok(robot_models::capabilities());
    }
    if basic_models::supported(model_id) {
        return Ok(basic_models::capabilities(model_id));
    }
    if media_targets::supported(model_id) {
        return Ok(media_targets::capabilities(model_id));
    }
    if laundry_models::supported(model_id) {
        return Ok(laundry_models::capabilities());
    }
    if model_id == HUMIDISTAT_V1 {
        return Ok(humidistat_model::capabilities());
    }
    if model_id == CHIME_V1 {
        return Ok(chime_model::capabilities());
    }
    if let Some(values) = alarm_models::capabilities(model_id) {
        return Ok(values.iter().map(|v| v.to_string()).collect());
    }
    let values = match model_id {
        BLASTER_V1 => blaster::CAPABILITIES,
        LOCK_CONFIGURABLE_V1 => {
            let mut capabilities = model_capabilities(LOCK_DEADBOLT_V1)?;
            capabilities.extend([
                "command.doorLockSetting".to_owned(),
                "event.doorLockOperation".to_owned(),
                "event.doorLockAlarm".to_owned(),
            ]);
            return Ok(capabilities);
        }
        LIGHT_RGB_DIMMER_V1 => &[
            "state.lightStartupSetting",
            "command.lightStartupSetting",
            "state.lightPreset",
            "command.selectLightPreset",
            "state.lightEffect",
            "command.setLightEffect",
            "state.lightOnOff",
            "command.lightOnOff",
            "state.lightSetting",
            "command.lightSetting",
            "state.lightBrightness",
            "command.setLightBrightness",
            "state.lightColorTemperature",
            "command.setLightColorTemperature",
            "state.lightColor",
            "command.setLightColor",
            "data.lightColorAttributes",
            "data.lightBrightnessAttributes",
            "data.lightColorTemperatureAttributes",
            "state.power",
            "state.energy",
        ][..],
        PLUG_ENERGY_V1 => &[
            "state.powerStartupSetting",
            "command.powerStartupSetting",
            "state.powerOnOff",
            "command.powerOnOff",
            "state.power",
            "state.energy",
        ][..],
        COVER_SHADE_V1 => &[
            "state.cover",
            "command.coverControl",
            "data.coverAttributes",
        ][..],
        COVER_GARAGE_DOOR_V1 => &[
            "state.cover",
            "command.coverControl",
            "data.coverAttributes",
            "state.contactSensor",
        ][..],
        LOCK_DEADBOLT_V1 => &[
            "state.doorLockSetting",
            "state.doorLock",
            "state.battery",
            "command.doorLock",
            "data.doorLockAttributes",
        ][..],
        CONTACT_SENSOR_V1 => &[
            "state.contactSensorSetting",
            "command.contactSensorSetting",
            "state.contactSensor",
            "state.battery",
            "state.tamperDetection",
        ][..],
        MOTION_SENSOR_V1 => &[
            "state.motionDetectionSetting",
            "command.motionDetectionSetting",
            "state.motionDetection",
            "state.battery",
            "state.tamperDetection",
        ][..],
        ILLUMINANCE_SENSOR_V1 => &["state.illuminance", "state.battery"][..],
        PRESENCE_SENSOR_V1 => &[
            "state.presenceDetectionSetting",
            "command.presenceDetectionSetting",
            "state.presenceDetection",
            "state.battery",
        ][..],
        LEAK_SENSOR_V1 => &[
            "state.waterDetectionSetting",
            "command.waterDetectionSetting",
            "state.waterDetection",
            "state.battery",
            "state.tamperDetection",
        ][..],
        AIR_MONITOR_V1 => &[
            "state.temperature",
            "state.humidity",
            "state.airComposition",
            "data.airCompositionAttributes",
            "state.airQuality",
            "data.airQualityAttributes",
            "state.battery",
        ][..],
        SMOKE_CO_ALARM_V1 => &[
            "state.smokeDetector",
            "state.carbonMonoxideDetector",
            "state.smokeDetectorSetting",
            "data.smokeDetectorAttributes",
            "data.carbonMonoxideDetectorAttributes",
            "command.testSmokeDetector",
            "command.testCarbonMonoxideDetector",
            "command.setSmokeDetectorSensitivity",
            "command.setSmokeDetectorMute",
            "command.setCarbonMonoxideDetectorMute",
            "state.battery",
            "state.tamperDetection",
        ][..],
        THERMOSTAT_FAN_V1 => &[
            "state.thermostat",
            "state.thermostatSetting",
            "command.thermostatSetting",
            "command.setThermostatMode",
            "command.setThermostatTemperature",
            "state.fan",
            "command.setFan",
        ][..],
        FAN_PURIFIER_V1 => &[
            "state.powerOnOff",
            "command.powerOnOff",
            "state.fan",
            "command.setFan",
            "state.airComposition",
            "data.airCompositionAttributes",
            "state.airQuality",
            "data.airQualityAttributes",
        ][..],
        SPEAKER_MEDIA_BROADCAST_V1 => &[
            "state.audioMute",
            "state.audioVolume",
            "state.mediaPlayback",
            "state.mediaTrack",
            "data.mediaBrowse",
            "command.setAudioVolume",
            "command.setAudioMute",
            "command.playMedia",
            "command.controlMediaPlayback",
            "command.broadcast",
        ][..],
        BUTTON_SCENE_V1 => &["state.battery", "event.buttonPress"][..],
        _ => return Err(anyhow!("unknown playground modelId: {}", model_id)),
    };
    let mut capabilities: Vec<String> = values.iter().map(|value| (*value).to_string()).collect();
    if capabilities.iter().any(|c| c == "state.battery") {
        capabilities.push("data.batteryAttributes".into());
    }
    Ok(capabilities)
}

pub fn exposes_capability(model_id: &str, capability: &str) -> bool {
    capabilities(model_id)
        .map(|items| items.iter().any(|item| item == capability))
        .unwrap_or(false)
}

fn detector_fields(capability: &str) -> Vec<(&'static str, &'static str)> {
    let smoke = capability == "state.smokeDetector";
    let mut fields = vec![
        (
            "alarmState",
            if smoke { "smokeState" } else { "coAlarmState" },
        ),
        (
            "alarmSeverity",
            if smoke { "smokeSeverity" } else { "coSeverity" },
        ),
        ("faultState", "detectorFault"),
        ("serviceState", "detectorService"),
        ("testState", "detectorTest"),
        ("testResult", "detectorTestResult"),
        ("muteState", "detectorMute"),
    ];
    if !smoke {
        fields.extend([
            ("concentration", "coConcentration"),
            ("concentrationState", "coConcentrationState"),
        ]);
    }
    fields
}
fn detector_state(attrs: &Map<String, Value>, capability: &str) -> Map<String, Value> {
    detector_fields(capability)
        .iter()
        .map(|(field, attr)| {
            let value = attrs
                .get(*attr)
                .filter(|v| match *field {
                    "concentration" => v.as_f64().is_some_and(|v| v.is_finite() && v >= 0.0),
                    _ => v.as_str().is_some_and(|s| match *field {
                        "alarmState" => ["clear", "detected"].contains(&s),
                        "alarmSeverity" => ["warning", "critical"].contains(&s),
                        "faultState" => ["normal", "fault"].contains(&s),
                        "serviceState" => ["normal", "expired"].contains(&s),
                        "testState" => ["idle", "testing"].contains(&s),
                        "testResult" => ["passed", "failed"].contains(&s),
                        "muteState" => ["muted", "unmuted"].contains(&s),
                        _ => ["low", "medium", "high", "critical"].contains(&s),
                    }),
                })
                .cloned()
                .unwrap_or(Value::Null);
            ((*field).into(), value)
        })
        .collect()
}
fn detector_command(
    attrs: &mut Map<String, Value>,
    capability: &str,
    req: &Map<String, Value>,
) -> Result<CommandOutcome> {
    if capability == "command.setSmokeDetectorSensitivity" {
        let value = required_string(req, "sensitivity")?;
        if !["low", "standard", "high"].contains(&value.as_str()) {
            return Err(anyhow!("Unsupported smoke sensitivity"));
        }
        attrs.insert("smokeSensitivity".into(), json!(value));
        return Ok(CommandOutcome::with_event(
            "state.smokeDetectorSetting",
            json!({"sensitivity":value}),
        ));
    }
    let caps = ["state.smokeDetector", "state.carbonMonoxideDetector"];
    let mut events = Vec::new();
    if capability.starts_with("command.test") {
        attrs.insert("detectorTest".into(), json!("testing"));
        attrs.insert("detectorTestResult".into(), Value::Null);
        for cap in caps {
            events.push(CommandEvent {
                capability: cap.into(),
                payload: json!(detector_state(attrs, cap)),
            });
        }
        attrs.insert("detectorTest".into(), json!("idle"));
        attrs.insert("detectorTestResult".into(), json!("passed"));
    } else {
        let value = required_string(req, "muteState")?;
        if !["muted", "unmuted"].contains(&value.as_str()) {
            return Err(anyhow!("muteState must be muted or unmuted"));
        }
        attrs.insert("detectorMute".into(), json!(value));
    }
    for cap in caps {
        events.push(CommandEvent {
            capability: cap.into(),
            payload: json!(detector_state(attrs, cap)),
        });
    }
    Ok(CommandOutcome {
        response: Value::Null,
        events,
    })
}

fn all_air_fields(model_id: &str) -> &'static [&'static str] {
    match model_id {
        AIR_MONITOR_V1 => &[
            "qualityState",
            "index",
            "co2",
            "co2State",
            "pm25",
            "pm25State",
            "vocPpb",
            "vocState",
        ],
        FAN_PURIFIER_V1 => &["qualityState", "index", "pm25", "pm25State"],
        _ => &[],
    }
}
fn air_sensor_fields(model_id: &str, capability: &str) -> Vec<&'static str> {
    let quality = capability == "state.airQuality";
    all_air_fields(model_id)
        .iter()
        .copied()
        .filter(|field| matches!(*field, "qualityState" | "index") == quality)
        .collect()
}
fn air_options(field: &str) -> &'static [&'static str] {
    match field {
        "qualityState" => &[
            "good",
            "fair",
            "moderate",
            "poor",
            "very poor",
            "extremely poor",
        ],
        _ => &["low", "medium", "high", "critical"],
    }
}

fn battery_fields(model: &str) -> &'static [&'static str] {
    match model {
        CONTACT_SENSOR_V1 => &["levelState"],
        PRESENCE_SENSOR_V1 => &["chargingState"],
        LOCK_DEADBOLT_V1
        | LOCK_CONFIGURABLE_V1
        | MOTION_SENSOR_V1
        | ILLUMINANCE_SENSOR_V1
        | LEAK_SENSOR_V1
        | AIR_MONITOR_V1
        | SMOKE_CO_ALARM_V1 => &["level", "chargingState"],
        BUTTON_SCENE_V1 => &["level"],
        _ => &[],
    }
}
fn battery_attribute(field: &str) -> &str {
    match field {
        "level" => "batteryLevel",
        "levelState" => "batteryLevelState",
        _ => "chargingState",
    }
}
fn battery_discovery(model: &str) -> Result<Map<String, Value>> {
    let fields = battery_fields(model);
    if fields.is_empty() {
        return Err(anyhow!("Model has no battery observations"));
    }
    let mut result = object_map(json!({"supportedStates":fields}))?;
    if fields.contains(&"levelState") {
        result.insert("levelStates".into(), json!(["normal", "low"]));
    }
    Ok(result)
}
fn battery_state(model: &str, attrs: &Map<String, Value>) -> Result<Map<String, Value>> {
    let mut result = Map::new();
    for field in battery_fields(model) {
        let value = attrs
            .get(battery_attribute(field))
            .cloned()
            .unwrap_or(Value::Null);
        let valid = value.is_null()
            || match *field {
                "level" => value
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && (0.0..=100.0).contains(&n)),
                "levelState" => value
                    .as_str()
                    .is_some_and(|s| ["normal", "low"].contains(&s)),
                _ => value.as_str().is_some_and(|s| {
                    ["charging", "discharging", "full", "notCharging"].contains(&s)
                }),
            };
        if !valid {
            return Err(anyhow!("Invalid battery {field}"));
        }
        result.insert((*field).into(), value);
    }
    if result.is_empty() {
        return Err(anyhow!("Model has no battery observations"));
    }
    Ok(result)
}

pub fn project_state(
    model_id: &str,
    attrs: &Map<String, Value>,
    capability: &str,
) -> Result<Map<String, Value>> {
    if model_id == CAMERA_MEDIA_V1 {
        return camera_media::state(attrs, capability);
    }
    if model_id == CAMERA_V1 {
        return camera_model::state(attrs, capability);
    }
    if model_id == BLASTER_V1 {
        return blaster::read(attrs, capability);
    }
    if energy_models::supported(model_id) {
        return energy_models::read(model_id, attrs, capability, &Map::new());
    }
    if kitchen_models::supported(model_id) {
        return kitchen_models::state(model_id, attrs, capability);
    }
    if water_models::supported(model_id) {
        return water_models::state(model_id, attrs, capability);
    }
    if robot_models::supported(model_id) {
        return robot_models::read(attrs, capability, &Map::new());
    }
    if basic_models::supported(model_id) {
        return basic_models::state(model_id, attrs, capability);
    }
    if media_targets::supported(model_id) {
        return media_targets::state(model_id, attrs, capability);
    }
    if laundry_models::supported(model_id) {
        return laundry_models::state(model_id, attrs, capability);
    }
    if model_id == HUMIDISTAT_V1 {
        return humidistat_model::state(attrs, capability);
    }
    if model_id == CHIME_V1 {
        return chime_model::state(attrs, capability);
    }
    if let Some(value) = alarm_models::state(model_id, attrs, capability) {
        return value;
    }

    if let Some((_, consumers)) = ATTRIBUTE_CAPABILITIES
        .iter()
        .find(|(data, _)| *data == capability)
    {
        return project_discovery(model_id, attrs, consumers[0], "$f1");
    }

    let report = match capability {
        "state.lightStartupSetting"
        | "state.powerStartupSetting"
        | "state.lightPreset"
        | "state.lightEffect"
        | "state.contactSensorSetting"
        | "state.waterDetectionSetting"
        | "state.motionDetectionSetting"
        | "state.presenceDetectionSetting"
        | "event.doorLockAlarm"
        | "event.doorLockOperation" => settings::read(attrs, capability),
        "state.lightSetting" => object_map(value_attr(attrs, "turnOn")?),
        "state.doorLockSetting" | "state.thermostatSetting" => {
            settings::read_configuration(attrs, capability)
        }
        "state.lightOnOff" | "state.powerOnOff" => Ok(object_map(json!({
            "state": if bool_attr(attrs, "on")? { "on" } else { "off" }
        }))?),
        "state.lightBrightness" => Ok(object_map(json!({
            "brightness": number_attr(attrs, "brightness")?
        }))?),
        "state.lightColorTemperature" => Ok(object_map(json!({
            "colorTemperature": number_attr(attrs, "colorTemperature")?
        }))?),
        "state.lightColor" => Ok(object_map(color_snapshot(attrs)?)?),
        "state.power" => {
            let mut readings =
                object_map(json!({"power": nullable_meter(attrs, "power", false)?}))?;
            if model_id == PLUG_ENERGY_V1 {
                for name in ["reactivePower", "apparentPower"] {
                    readings.insert(name.into(), nullable_meter(attrs, name, false)?);
                }
            }
            Ok(readings)
        }
        "state.energy" => Ok(object_map(json!({
            "importedEnergy": nullable_meter(attrs, "importedEnergy", true)?
        }))?),
        "state.cover" => cover_snapshot(attrs),
        "state.contactSensor" => Ok(object_map(json!({
            "state": string_attr(attrs, "contactState")?
        }))?),
        "state.doorLock" => {
            let mut state = object_map(json!({"lockState":string_attr(attrs,"lockState")?}))?;
            if let Some(v) = attrs.get("remoteOperationState") {
                legacy_validation::choice(v, &["enabled", "disabled"])?;
                state.insert("remoteOperationState".into(), v.clone());
            }
            Ok(state)
        }
        "state.battery" => battery_state(model_id, attrs),
        "state.tamperDetection" => Ok(object_map(json!({
            "state": string_attr(attrs, "tamperState")?
        }))?),
        "state.motionDetection" => Ok(object_map(json!({
            "state": string_attr(attrs, "motionState")?
        }))?),
        "state.illuminance" => Ok(object_map(json!({
            "illuminanceLux": number_attr(attrs, "illuminanceLux")?
        }))?),
        "state.presenceDetection" => Ok(object_map(json!({
            "state": string_attr(attrs, "presenceState")?
        }))?),
        "state.waterDetection" => Ok(object_map(json!({
            "state": string_attr(attrs, "waterState")?
        }))?),
        "state.temperature" => Ok(object_map(json!({
            "temperature": value_attr(attrs, "temperature")?
        }))?),
        "state.humidity" => Ok(object_map(json!({
            "humidity": number_attr(attrs, "humidity")?
        }))?),
        "state.airComposition" | "state.airQuality" => Ok(air_sensor_fields(model_id, capability)
            .iter()
            .map(|field| {
                let value = attrs
                    .get(*field)
                    .filter(|v| {
                        if field.ends_with("State") {
                            v.as_str().is_some_and(|s| air_options(field).contains(&s))
                        } else {
                            v.as_f64().is_some_and(|n| n.is_finite() && n >= 0.0)
                        }
                    })
                    .cloned()
                    .unwrap_or(Value::Null);
                ((*field).into(), value)
            })
            .collect()),
        "state.smokeDetector" | "state.carbonMonoxideDetector" => {
            Ok(detector_state(attrs, capability))
        }
        "state.smokeDetectorSetting" => Ok(object_map(
            json!({"sensitivity":attrs.get("smokeSensitivity").filter(|v|v.as_str().is_some_and(|s|["low","standard","high"].contains(&s))).cloned().unwrap_or(Value::Null)}),
        )?),
        "state.fan" => fan_state(attrs),
        "state.thermostat" => Ok(object_map(json!({
            "outdoorTemperature":value_attr(attrs,"outdoorTemperature")?,
            "occupancyState":value_attr(attrs,"occupancyState")?,
            "errors":value_attr(attrs,"errors")?,
            "temperature": value_attr(attrs, "temperature")?,
            "hvacMode": string_attr(attrs, "hvacMode")?,
            "presetMode": string_attr(attrs, "presetMode")?,
            "runningState": string_attr(attrs, "runningState")?,
            "coolingSetpoint": value_attr(attrs, "coolingSetpoint")?,
            "heatingSetpoint": value_attr(attrs, "heatingSetpoint")?
        }))?),
        "state.audioMute" => Ok(object_map(json!({
            "state": if bool_attr(attrs, "muted")? { "mute" } else { "unmute" }
        }))?),
        "state.audioVolume" => Ok(object_map(json!({
            "volume": number_attr(attrs, "volume")?
        }))?),
        "state.mediaPlayback" => Ok(object_map(json!({
            "state": string_attr(attrs, "playbackState")?,
            "elapsedTime": {"_type":"Duration","unit":"sec","value":number_attr(attrs,"elapsedTime")?},
            "totalTime": {"_type":"Duration","unit":"sec","value":number_attr(attrs,"totalTime")?}
        }))?),
        "state.mediaTrack" => object_attr(attrs, "track"),
        "data.mediaBrowse" => Ok(object_map(json!({
            "items": attrs.get("mediaItems").cloned().unwrap_or_else(|| Value::Array(Vec::new()))
        }))?),
        "event.buttonPress" => Ok(object_map(json!({
            "occurred": true,
            "pressedType": string_attr(attrs, "lastPressType")?
        }))?),
        _ => Err(anyhow!(
            "playground model {} cannot project state for capability {}",
            model_id,
            capability
        )),
    }?;
    legacy_validation::reading(model_id, attrs, capability, &report)?;
    Ok(report)
}

pub fn project_discovery(
    model_id: &str,
    attrs: &Map<String, Value>,
    capability: &str,
    _alias: &str,
) -> Result<Map<String, Value>> {
    if model_id == CAMERA_MEDIA_V1 {
        return camera_media::discovery(capability);
    }
    if model_id == CAMERA_V1 {
        return camera_model::attributes(attrs, capability);
    }
    if model_id == BLASTER_V1 {
        return blaster::discovery(attrs, capability, _alias);
    }
    if energy_models::supported(model_id) {
        return energy_models::discovery(model_id, attrs, capability, &Map::new());
    }
    if kitchen_models::supported(model_id) {
        return kitchen_models::discovery(model_id, attrs, capability);
    }
    if water_models::supported(model_id) {
        return water_models::discovery(model_id, attrs, capability);
    }
    if robot_models::supported(model_id) {
        return robot_models::discovery(attrs, capability, &Map::new());
    }
    if basic_models::supported(model_id) {
        return basic_models::discovery(model_id, attrs, capability);
    }
    if media_targets::supported(model_id) {
        return media_targets::discovery(model_id, attrs, capability);
    }
    if laundry_models::supported(model_id) {
        ensure!(
            laundry_models::capabilities()
                .iter()
                .any(|c| c == capability),
            "Unsupported laundry discovery"
        );
        return laundry_models::discovery(model_id, attrs);
    }
    if model_id == HUMIDISTAT_V1 {
        return humidistat_model::discovery(attrs, capability);
    }
    if model_id == CHIME_V1 {
        return chime_model::discovery(attrs, capability);
    }
    if let Some(value) = alarm_models::discovery(model_id, attrs, capability, _alias) {
        return value;
    }

    match capability {
        "data.mediaAttributes" => object_map(
            json!({"supportedStates":["elapsedTime","totalTime"],"supportedCommands":["play","pause","stop","nextTrack","previousTrack"],"supportedSources":["providerMediaContentId","mediaContent","url"],"supportedArtifactKinds":["audio"],"supportedMediaKinds":["audio","video","image"]}),
        ),
        "state.battery" | "data.batteryAttributes" => battery_discovery(model_id),
        "state.smokeDetector"
        | "state.smokeDetectorSetting"
        | "command.setSmokeDetectorSensitivity"
        | "command.setSmokeDetectorMute" => Ok(object_map(
            json!({"supportedStates":["alarmSeverity","faultState","serviceState","testState","testResult","muteState","sensitivity"],"availableSensitivities":["low","standard","high"],"availableMuteStates":["muted","unmuted"]}),
        )?),
        "state.carbonMonoxideDetector" | "command.setCarbonMonoxideDetectorMute" => Ok(object_map(
            json!({"supportedStates":["concentration","concentrationState","alarmState","alarmSeverity","faultState","serviceState","testState","testResult","muteState"],"concentrationStates":["low","medium","high","critical"],"availableMuteStates":["muted","unmuted"]}),
        )?),
        "state.power" => object_map(if model_id == PLUG_ENERGY_V1 {
            json!({"supportedMeasurements":["activePower","reactivePower","apparentPower"]})
        } else {
            json!({"supportedMeasurements":["activePower"]})
        }),
        "state.energy" => Ok(object_map(json!({"supportedCounters":["importedEnergy"]}))?),
        "state.airComposition" | "state.airQuality" => {
            let fields = air_sensor_fields(model_id, capability);
            if fields.is_empty() {
                return Err(anyhow!("Model has no observations for {capability}"));
            }
            let mut out = object_map(json!({"supportedStates":fields}))?;
            if fields.contains(&"index") {
                out.insert("indexScale".into(), json!("playground:air-index-v1"));
            }
            for field in fields.iter().filter(|field| field.ends_with("State")) {
                out.insert(format!("{field}s"), json!(air_options(field)));
            }
            Ok(out)
        }

        "state.mediaPlayback" | "command.playMedia" | "command.controlMediaPlayback" => object_map(
            json!({"supportedStates":["elapsedTime","totalTime"],"supportedCommands":["play","pause","stop","nextTrack","previousTrack"],"supportedSources":["providerMediaContentId","mediaContent","url"],"supportedArtifactKinds":["audio"],"supportedMediaKinds":["audio","video","image"]}),
        ),
        "state.lightColor" | "command.setLightColor" | "data.lightColorAttributes" => {
            Ok(object_map(light_color::attributes(false, None))?)
        }
        "state.lightSetting" | "command.lightSetting" => object_map(json!({
            "supportedStates":["turnOnBrightness","turnOnBrightnessMode","fadeInDuration","fadeOutDuration"],
            "supportedSettings":["turnOnBrightness","turnOnBrightnessMode","fadeInDuration","fadeOutDuration"],
            "reportableTurnOnBrightnessModes":["deviceDefault","restore"],
            "selectableTurnOnBrightnessModes":["deviceDefault","restore"]
        })),
        "command.setLightBrightness" | "data.lightBrightnessAttributes" => {
            Ok(object_map(json!({"supportedSettings":[]}))?)
        }
        "state.lightColorTemperature" | "command.setLightColorTemperature" => {
            Ok(object_map(json!({
                "supportedSettings": [],
                "min": number_attr(attrs, "minColorTemperature")?,
                "max": number_attr(attrs, "maxColorTemperature")?
            }))?)
        }
        "state.lightStartupSetting"
        | "command.lightStartupSetting"
        | "state.powerStartupSetting"
        | "command.powerStartupSetting"
        | "state.lightPreset"
        | "command.selectLightPreset"
        | "state.lightEffect"
        | "command.setLightEffect"
        | "state.contactSensorSetting"
        | "state.waterDetectionSetting"
        | "state.motionDetectionSetting"
        | "state.presenceDetectionSetting"
        | "command.contactSensorSetting"
        | "command.waterDetectionSetting"
        | "command.motionDetectionSetting"
        | "command.presenceDetectionSetting" => settings::attributes(attrs, capability),
        "state.doorLockSetting"
        | "command.doorLockSetting"
        | "state.doorLock"
        | "command.doorLock"
        | "event.doorLockAlarm"
        | "event.doorLockOperation"
            if model_id == LOCK_CONFIGURABLE_V1 =>
        {
            let mut meta = project_discovery(LOCK_DEADBOLT_V1, attrs, "state.doorLock", "$f1")?;
            meta.insert(
                "selectableSoundVolumes".into(),
                meta["reportableSoundVolumes"].clone(),
            );
            meta.insert(
                "reportableOperations".into(),
                meta["supportedCommands"].clone(),
            );
            meta.extend(object_map(json!({
                "supportedStates":["remoteOperationState","oneTouchLocking","insideStatusLight","privacyButton"],
                "supportedSettings":["oneTouchLocking","insideStatusLight","privacyButton"],
                "reportableOperatingModes":settings::LOCK_MODES,"selectableOperatingModes":settings::LOCK_MODES,
                "reportableOperationLightModes":settings::LIGHT_MODES,"selectableOperationLightModes":settings::LIGHT_MODES,
                "reportableAlarms":settings::ALARMS
            }))?);
            meta.insert("operationResults".into(), json!(["succeeded", "failed"]));
            meta.insert(
                "operationSources".into(),
                json!(["manual", "remote", "keypad"]),
            );
            meta.insert(
                "operationFailureReasons".into(),
                json!(["invalidCredential", "jammed"]),
            );
            Ok(meta)
        }
        "state.doorLockSetting" | "state.doorLock" | "command.doorLock" => Ok(object_map(json!({
            "reportableSoundVolumes":["silent","low","medium","high"],
            "supportedCommands": ["lock", "unlock", "unlatch"],
            "pinCodeRequirement": "unsupported"
        }))?),
        "state.cover" | "command.coverControl" => cover_discovery(attrs),
        "state.fan" | "command.setFan" => Ok(object_map(json!({
            "reportableModes": value_attr(attrs,"reportableFanModes")?,
            "selectableModes": value_attr(attrs,"selectableFanModes")?,
            "supportedStates": ["mode","speed","oscillation","windMode"],
            "supportedSettings": ["mode","speed","oscillation","windMode"],
            "reportableWindModes": value_attr(attrs,"reportableFanWindModes")?,
            "selectableWindModes": value_attr(attrs,"selectableFanWindModes")?,
            "reportableOscillationModes": value_attr(attrs,"reportableFanOscillationModes")?,
            "selectableOscillationModes": value_attr(attrs,"selectableFanOscillationModes")?
        }))?),
        "command.thermostatSetting"
        | "state.thermostatSetting"
        | "state.thermostat"
        | "command.setThermostatMode"
        | "command.setThermostatTemperature" => Ok(object_map(json!({
            "hardwareMinCoolingSetpoint":temperature(16.0,"C"), "hardwareMaxCoolingSetpoint":temperature(35.0,"C"),
            "hardwareMinHeatingSetpoint":temperature(5.0,"C"), "hardwareMaxHeatingSetpoint":temperature(32.0,"C"),
            "reportableDisplayTemperatureUnits":["celsius","fahrenheit"],
            "selectableDisplayTemperatureUnits":["celsius","fahrenheit"],
            "supportedStates": value_attr(attrs, "thermostatSupportedStates")?,
            "supportedSettings": value_attr(attrs, "thermostatSupportedSettings")?,
            "minCoolingSetpoint": value_attr(attrs, "minCoolingSetpoint")?,
            "maxCoolingSetpoint": value_attr(attrs, "maxCoolingSetpoint")?,
            "minHeatingSetpoint": value_attr(attrs, "minHeatingSetpoint")?,
            "maxHeatingSetpoint": value_attr(attrs, "maxHeatingSetpoint")?,
            "reportableHvacModes": value_attr(attrs,"reportableHvacModes")?,
            "selectableHvacModes": value_attr(attrs,"selectableHvacModes")?,
            "reportablePresetModes": value_attr(attrs,"reportablePresetModes")?,
            "selectablePresetModes": value_attr(attrs,"selectablePresetModes")?
        }))?),
        "event.buttonPress" => Ok(object_map(json!({
            "supportedPressTypes": value_attr(attrs, "supportedPressTypes")?
        }))?),
        "data.broadcastAttributes" | "command.broadcast" => Ok(object_map(json!({
            "supportedInputs": ["audio", "text"],
            "supportedSettings": ["volume", "priority"],
            "selectablePriorities": ["low", "high"]
        }))?),
        _ => Ok(Map::new()),
    }
}

fn requires_selection(cap: &str) -> bool {
    alarm_models::parameterized_data(cap)
        || video_zones::parameterized(cap)
        || robot_models::parameterized(cap)
        || cap == "data.powerAdjustmentCheck"
}

pub fn project_capability_data(
    model_id: &str,
    attrs: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    let mut data = Map::new();
    for capability in capabilities(model_id)? {
        if (model_id == CAMERA_MEDIA_V1 && is_runtime_media_capability(&capability))
            || requires_selection(&capability)
        {
            continue;
        }
        let mut entry = Map::new();
        if capability.starts_with("state.")
            || capability.starts_with("data.")
            || capability.starts_with("event.")
        {
            entry.insert(
                "states".to_string(),
                Value::Object(project_state(model_id, attrs, &capability)?),
            );
        }
        let discovery = project_discovery(model_id, attrs, &capability, "$f1")?;
        if !discovery.is_empty() {
            entry.insert("attributes".to_string(), Value::Object(discovery));
        }
        if !entry.is_empty() {
            data.insert(capability, Value::Object(entry));
        }
    }
    Ok(data)
}

pub fn apply_observed_payload(
    model_id: &str,
    attrs: &mut Map<String, Value>,
    capability: &str,
    payload: &Map<String, Value>,
) -> Result<()> {
    ensure!(
        capability.starts_with("state.") || capability.starts_with("event."),
        "Expected a state or event observation"
    );
    ensure!(
        exposes_capability(model_id, capability),
        "Unsupported model observation"
    );
    let mut next = attrs.clone();
    apply_observed_payload_inner(model_id, &mut next, capability, payload)?;
    if model_id == LIGHT_RGB_DIMMER_V1 {
        settings::reconcile_light_report(attrs, &mut next, capability);
    }
    validate_attributes(model_id, &next)?;
    *attrs = next;
    Ok(())
}

fn apply_observed_payload_inner(
    model_id: &str,
    attrs: &mut Map<String, Value>,
    capability: &str,
    payload: &Map<String, Value>,
) -> Result<()> {
    if model_id == CAMERA_MEDIA_V1 {
        return camera_media::observe(attrs, capability, payload);
    }
    if model_id == CAMERA_V1 {
        return camera_model::observe(attrs, capability, payload);
    }
    if model_id == BLASTER_V1 {
        return blaster::observe(attrs, payload);
    }
    if energy_models::supported(model_id) {
        return energy_models::observe(model_id, attrs, capability, payload);
    }
    if kitchen_models::supported(model_id) {
        return kitchen_models::observe(model_id, attrs, capability, payload);
    }
    if water_models::supported(model_id) {
        return water_models::observe(model_id, attrs, capability, payload);
    }
    if robot_models::supported(model_id) {
        return robot_models::observe(attrs, capability, payload);
    }
    if basic_models::supported(model_id) {
        return basic_models::observe(model_id, attrs, capability, payload);
    }
    if media_targets::supported(model_id) {
        return media_targets::observe(model_id, attrs, capability, payload);
    }
    if laundry_models::supported(model_id) {
        return laundry_models::observe(model_id, attrs, capability, payload);
    }
    if model_id == HUMIDISTAT_V1 {
        return humidistat_model::observe(attrs, capability, payload);
    }
    if model_id == CHIME_V1 {
        return chime_model::observe(attrs, capability, payload);
    }
    if alarm_models::capabilities(model_id).is_some() {
        ensure!(
            exposes_capability(model_id, capability),
            "Unsupported model observation"
        );
        return alarm_models::observe(model_id, attrs, capability, payload).unwrap();
    }

    if !exposes_capability(model_id, capability) {
        return Err(anyhow!(
            "playground model {} does not expose capability {}",
            model_id,
            capability
        ));
    }
    if matches!(
        capability,
        "state.lightStartupSetting"
            | "state.powerStartupSetting"
            | "state.lightPreset"
            | "state.lightEffect"
            | "state.contactSensorSetting"
            | "state.waterDetectionSetting"
            | "state.motionDetectionSetting"
            | "state.presenceDetectionSetting"
            | "event.doorLockAlarm"
            | "event.doorLockOperation"
    ) {
        return settings::observe(attrs, capability, payload);
    }
    if capability == "state.lightSetting" {
        patch_light_setting(attrs, payload)?;
        return Ok(());
    }
    if capability == "state.mediaTrack" {
        // A track is a new snapshot. Its optional fields are checked by the
        // model validator, independently of which fields the last track had.
        ensure!(!payload.is_empty(), "Empty media track");
        attrs.insert("track".into(), Value::Object(payload.clone()));
        return Ok(());
    }
    let fields = project_state(model_id, attrs, capability)?;
    ensure!(
        !payload.is_empty() && payload.keys().all(|key| fields.contains_key(key)),
        "Unknown or empty observation fields"
    );
    if capability == "event.buttonPress" {
        ensure!(
            payload.get("occurred") == Some(&Value::Bool(true)),
            "A button event requires occurred: true"
        );
    }
    if capability == "state.lightColor" {
        ensure!(
            payload
                .keys()
                .all(|k| ["hue", "saturation"].contains(&k.as_str())),
            "This fixture accepts hue/saturation feedback"
        );
    }
    match capability {
        "state.audioVolume" => copy_payload_field(attrs, payload, "volume", "volume")?,
        "state.audioMute" => {
            let value = required_string(payload, "state")?;
            ensure!(
                ["mute", "unmute"].contains(&value.as_str()),
                "Invalid audio mute state"
            );
            attrs.insert("muted".to_string(), Value::Bool(value == "mute"));
        }
        "state.mediaPlayback" => {
            if let Some(v) = payload.get("state") {
                attrs.insert("playbackState".into(), v.clone());
            }
            for k in ["elapsedTime", "totalTime"] {
                if let Some(v) = payload.get(k) {
                    observed_duration(v)?;
                    attrs.insert(k.into(), json!(duration_seconds(Some(v)).unwrap()));
                }
            }
        }
        "data.mediaBrowse" => {
            if let Some(value) = payload.get("items") {
                attrs.insert("mediaItems".to_string(), value.clone());
            }
        }
        "state.lightOnOff" | "state.powerOnOff" => {
            let value = required_string(payload, "state")?;
            ensure!(
                ["on", "off"].contains(&value.as_str()),
                "Invalid on/off state"
            );
            attrs.insert("on".to_string(), Value::Bool(value == "on"));
        }
        "state.doorLockSetting" | "state.thermostatSetting" => {
            settings::patch_configuration(attrs, capability, payload)?
        }

        "state.lightBrightness" => copy_payload_field(attrs, payload, "brightness", "brightness")?,
        "state.lightColorTemperature" => {
            copy_payload_field(attrs, payload, "colorTemperature", "colorTemperature")?
        }
        "state.lightColor" => {
            let color = light_color::from_hs(
                required_number(payload, "hue")?,
                required_number(payload, "saturation")?,
            )
            .map_err(anyhow::Error::msg)?;
            attrs.insert("colorHue".into(), json!(color.hue));
            attrs.insert("colorSaturation".into(), json!(color.saturation));
            attrs.insert("colorSnapshot".into(), color.snapshot());
        }
        "state.power" => attrs.extend(payload.clone()),
        "state.energy" => copy_payload_field(attrs, payload, "importedEnergy", "importedEnergy")?,
        "state.cover" => {
            let mut next = attrs.clone();
            let mut allowed = vec![
                "openingState",
                "motionState",
                "targetOpening",
                "remainingTime",
                "errors",
            ];
            if bool_attr(attrs, "canGetPosition")? {
                allowed.push("opening");
            }
            ensure!(
                !payload.is_empty() && payload.keys().all(|key| allowed.contains(&key.as_str())),
                "Unsupported cover observation"
            );
            if payload.get("motionState").is_some_and(|v| v == "stopped")
                && attrs.get("coverMotionState").and_then(Value::as_str) != Some("stopped")
            {
                // Apply explicit readings last, including unknown target or time.
                stop_cover_motion(&mut next);
            }
            copy_optional_payload_fields(
                &mut next,
                payload,
                &[
                    ("openingState", "coverState"),
                    ("motionState", "coverMotionState"),
                    ("opening", "coverPosition"),
                    ("targetOpening", "coverTarget"),
                    ("remainingTime", "coverRemaining"),
                    ("errors", "coverErrors"),
                ],
            );
            cover_snapshot(&next)?;
            *attrs = next;
        }
        "state.contactSensor" => copy_payload_field(attrs, payload, "state", "contactState")?,
        "state.doorLock" => copy_optional_payload_fields(
            attrs,
            payload,
            &[
                ("lockState", "lockState"),
                ("remoteOperationState", "remoteOperationState"),
            ],
        ),
        "state.battery" => {
            let mut staged = attrs.clone();
            let fields = battery_fields(model_id);
            if payload.is_empty() || payload.keys().any(|key| !fields.contains(&key.as_str())) {
                return Err(anyhow!("Unsupported battery observation"));
            }
            for field in fields {
                if let Some(value) = payload.get(*field) {
                    staged.insert(battery_attribute(field).into(), value.clone());
                }
            }
            battery_state(model_id, &staged)?;
            *attrs = staged;
        }
        "state.tamperDetection" => copy_payload_field(attrs, payload, "state", "tamperState")?,
        "state.motionDetection" => {
            copy_payload_field(attrs, payload, "state", "motionState")?;
            let remaining = if attrs["motionState"] == "motion" {
                attrs["holdSeconds"].clone()
            } else {
                json!(0)
            };
            attrs.insert("remainingSeconds".into(), remaining);
        }
        "state.illuminance" => {
            copy_payload_field(attrs, payload, "illuminanceLux", "illuminanceLux")?
        }
        "state.presenceDetection" => copy_payload_field(attrs, payload, "state", "presenceState")?,
        "state.waterDetection" => copy_payload_field(attrs, payload, "state", "waterState")?,
        "state.temperature" => copy_payload_field(attrs, payload, "temperature", "temperature")?,
        "state.humidity" => copy_payload_field(attrs, payload, "humidity", "humidity")?,
        "state.airComposition" | "state.airQuality" => {
            for field in air_sensor_fields(model_id, capability) {
                if let Some(value) = payload.get(field) {
                    attrs.insert(field.into(), value.clone());
                }
            }
        }
        "state.smokeDetector" | "state.carbonMonoxideDetector" => {
            for (field, attr) in detector_fields(capability) {
                if let Some(value) = payload.get(field) {
                    attrs.insert(attr.into(), value.clone());
                }
            }
        }
        "state.smokeDetectorSetting" => {
            copy_payload_field(attrs, payload, "sensitivity", "smokeSensitivity")?
        }
        "state.fan" => {
            let mut next = attrs.clone();
            ensure!(
                !payload.is_empty()
                    && payload
                        .keys()
                        .all(|k| ["mode", "speed", "oscillation", "windMode"].contains(&k.as_str())),
                "Invalid fan observation"
            );
            copy_optional_payload_fields(
                &mut next,
                payload,
                &[
                    ("mode", "fanMode"),
                    ("speed", "fanSpeed"),
                    ("windMode", "fanWindMode"),
                    ("oscillation", "fanOscillation"),
                ],
            );
            fan_state(&next)?;
            *attrs = next;
        }
        "state.thermostat" => {
            copy_optional_payload_fields(
                attrs,
                payload,
                &[
                    ("temperature", "temperature"),
                    ("outdoorTemperature", "outdoorTemperature"),
                    ("errors", "errors"),
                    ("occupancyState", "occupancyState"),
                    ("hvacMode", "hvacMode"),
                    ("presetMode", "presetMode"),
                    ("runningState", "runningState"),
                    ("coolingSetpoint", "coolingSetpoint"),
                    ("heatingSetpoint", "heatingSetpoint"),
                ],
            );
        }
        "event.buttonPress" => {
            copy_payload_field(attrs, payload, "pressedType", "lastPressType")?;
        }
        _ => {
            return Err(anyhow!(
                "playground observed payload does not support capability {}",
                capability
            ))
        }
    }
    Ok(())
}

pub fn snapshot_device(
    instance: &DeviceInstance,
    history: Vec<CommandHistoryEntry>,
) -> Result<DeviceSnapshot> {
    Ok(DeviceSnapshot {
        id: instance.id.clone(),
        display_name: instance.display_name.clone(),
        model_id: instance.model_id.clone(),
        capabilities: capabilities(&instance.model_id)?,
        attributes: instance.attributes.clone(),
        capability_data: project_capability_data(&instance.model_id, &instance.attributes)?,
        command_history: history,
    })
}

pub fn handle_command(
    model_id: &str,
    attrs: &mut Map<String, Value>,
    capability: &str,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        capability.starts_with("command.") && exposes_capability(model_id, capability),
        "Unsupported model command"
    );
    let mut next = attrs.clone();
    let mut outcome = handle_command_inner(model_id, &mut next, capability, request)?;
    if model_id == LIGHT_RGB_DIMMER_V1
        && (matches!(
            capability,
            "command.setLightBrightness"
                | "command.setLightColorTemperature"
                | "command.setLightColor"
        ) || (capability == "command.lightOnOff" && next["on"] == false))
    {
        settings::clear_lighting_mode(&mut next);
    }
    validate_attributes(model_id, &next)?;
    // Commands may also change related observations (power, contact, track).
    // Publish those actual changes without duplicating explicit transition events.
    for cap in capabilities(model_id)?
        .iter()
        .filter(|c| c.starts_with("state."))
    {
        if (model_id == CAMERA_MEDIA_V1 && is_runtime_media_capability(cap))
            || requires_selection(cap)
            || outcome.events.iter().any(|e| e.capability == *cap)
        {
            continue;
        }
        let after = project_state(model_id, &next, cap)?;
        if project_state(model_id, attrs, cap).is_ok_and(|before| before != after) {
            outcome.events.push(CommandEvent {
                capability: cap.clone(),
                payload: json!(after),
            });
        }
    }
    *attrs = next;
    Ok(outcome)
}

fn handle_command_inner(
    model_id: &str,
    attrs: &mut Map<String, Value>,
    capability: &str,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    if model_id == CAMERA_MEDIA_V1 {
        return camera_media::command(attrs, capability, request);
    }
    if model_id == CAMERA_V1 {
        return camera_model::command(attrs, capability, request);
    }
    if model_id == BLASTER_V1 {
        return blaster::command(attrs, capability, request);
    }
    if energy_models::supported(model_id) {
        return energy_models::command(model_id, attrs, capability, request);
    }
    if kitchen_models::supported(model_id) {
        return kitchen_models::command(model_id, attrs, capability, request);
    }
    if water_models::supported(model_id) {
        return water_models::command(model_id, attrs, capability, request);
    }
    if robot_models::supported(model_id) {
        return robot_models::command(attrs, capability, request);
    }
    if basic_models::supported(model_id) {
        return basic_models::command(model_id, attrs, capability, request);
    }
    if media_targets::supported(model_id) {
        return media_targets::command(model_id, attrs, capability, request);
    }
    if laundry_models::supported(model_id) {
        return laundry_models::command(model_id, attrs, capability, request);
    }
    if model_id == HUMIDISTAT_V1 {
        return humidistat_model::command(attrs, capability, request);
    }
    if model_id == CHIME_V1 {
        return chime_model::command(attrs, capability, request);
    }
    if alarm_models::capabilities(model_id).is_some() {
        ensure!(
            exposes_capability(model_id, capability),
            "Unsupported model command"
        );
        return alarm_models::command(model_id, attrs, capability, request).unwrap();
    }

    if !exposes_capability(model_id, capability) {
        return Err(anyhow!(
            "playground model {} does not expose capability {}",
            model_id,
            capability
        ));
    }
    legacy_validation::command(capability, request)?;
    if matches!(
        capability,
        "command.setLightColor" | "command.setLightBrightness" | "command.setLightColorTemperature"
    ) {
        if let Some(duration) = request.get("transitionDuration").filter(|v| !v.is_null()) {
            ensure!(
                duration["_type"] == "Duration"
                    && matches!(
                        duration["unit"].as_str(),
                        Some("ms" | "sec" | "min" | "hour" | "day")
                    )
                    && duration["value"].as_f64() == Some(0.),
                "Playground lights support only omitted or zero transitionDuration"
            );
        }
    }
    match capability {
        "command.testSmokeDetector"
        | "command.testCarbonMonoxideDetector"
        | "command.setSmokeDetectorSensitivity"
        | "command.setSmokeDetectorMute"
        | "command.setCarbonMonoxideDetectorMute" => detector_command(attrs, capability, request),
        "command.selectLightPreset"
        | "command.setLightEffect"
        | "command.lightStartupSetting"
        | "command.powerStartupSetting"
        | "command.contactSensorSetting"
        | "command.waterDetectionSetting"
        | "command.motionDetectionSetting"
        | "command.presenceDetectionSetting" => settings::command(attrs, capability, request),
        "command.doorLockSetting" => {
            settings::patch_configuration(attrs, "state.doorLockSetting", request)?;
            projected_event(attrs, "state.doorLockSetting")
        }
        "command.lightSetting" => {
            patch_light_setting(attrs, request)?;
            projected_event(attrs, "state.lightSetting")
        }
        "command.thermostatSetting" => {
            settings::patch_configuration(attrs, "state.thermostatSetting", request)?;
            projected_event(attrs, "state.thermostatSetting")
        }
        "command.lightOnOff" => {
            if request.get("command").and_then(Value::as_str) == Some("on")
                && !bool_attr(attrs, "on")?
            {
                if let Some(level) = attrs["turnOn"].get("turnOnBrightness").cloned() {
                    attrs.insert("brightness".into(), level);
                }
            }
            set_on_off(attrs, request, "state.lightOnOff")
        }
        "command.powerOnOff" => set_on_off(attrs, request, "state.powerOnOff"),
        "command.setLightBrightness" => set_brightness(attrs, request),
        "command.setLightColorTemperature" => set_color_temperature(attrs, request),
        "command.setLightColor" => set_color(attrs, request),
        "command.coverControl" => control_cover(attrs, request),
        "command.doorLock" => door_lock(attrs, request),
        "command.setFan" => set_fan(attrs, request),
        "command.setThermostatMode" => set_thermostat_mode(attrs, request),
        "command.setThermostatTemperature" => set_thermostat_temperature(attrs, request),
        "command.setAudioVolume" => speaker_set_audio_volume(attrs, request),
        "command.setAudioMute" => speaker_set_audio_mute(attrs, request),
        "command.playMedia" => speaker_play_media(attrs, request),
        "command.controlMediaPlayback" => speaker_control_media_playback(attrs, request),
        "command.broadcast" => speaker_broadcast(attrs, request),
        _ => Err(anyhow!(
            "unsupported playground command capability {} for model {}",
            capability,
            model_id
        )),
    }
}

fn speaker_set_audio_volume(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let volume = required_number(request, "volume")?;
    legacy_validation::number(&json!(volume), 0., 100.)?;
    attrs.insert("volume".to_string(), json!(volume));
    let payload = project_state(SPEAKER_MEDIA_BROADCAST_V1, attrs, "state.audioVolume")?;
    Ok(CommandOutcome::with_event(
        "state.audioVolume",
        Value::Object(payload),
    ))
}

fn set_on_off(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
    state_capability: &'static str,
) -> Result<CommandOutcome> {
    let command = required_string(request, "command")?;
    let on = match command.as_str() {
        "on" => true,
        "off" => false,
        _ => return Err(anyhow!("unsupported onOff command: {}", command)),
    };
    apply_power(attrs, on);
    projected_event(attrs, state_capability)
}

fn apply_power(attrs: &mut Map<String, Value>, on: bool) {
    attrs.insert("on".to_string(), Value::Bool(on));
    if attrs.contains_key("power") {
        attrs.insert("power".to_string(), json!(if on { 8.0 } else { 0.0 }));
    }
    if attrs.contains_key("reactivePower") {
        attrs.insert("reactivePower".into(), json!(if on { 6.0 } else { 0.0 }));
        attrs.insert("apparentPower".into(), json!(if on { 10.0 } else { 0.0 }));
    }
}

fn set_brightness(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let brightness = required_number(request, "brightness")?;
    legacy_validation::number(&json!(brightness), 1., 100.)?;
    attrs.insert("brightness".to_string(), json!(brightness));
    projected_event(attrs, "state.lightBrightness")
}

fn set_color_temperature(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let min = attrs
        .get("minColorTemperature")
        .and_then(Value::as_f64)
        .unwrap_or(1000.0);
    let max = attrs
        .get("maxColorTemperature")
        .and_then(Value::as_f64)
        .unwrap_or(10000.0);
    let value = required_number(request, "colorTemperature")?;
    legacy_validation::number(&json!(value), min, max)?;
    attrs.insert("colorTemperature".to_string(), json!(value));
    projected_event(attrs, "state.lightColorTemperature")
}

fn color_snapshot(attrs: &Map<String, Value>) -> Result<Value> {
    if ["colorHue", "colorSaturation"]
        .iter()
        .any(|key| attrs.get(*key).is_some_and(Value::is_null))
    {
        return Ok(light_color::unknown());
    }
    if let Some(color) = attrs.get("colorSnapshot") {
        if attrs.get("colorHue") == color.get("hue")
            && attrs.get("colorSaturation") == color.get("saturation")
        {
            return Ok(color.clone());
        }
    }
    light_color::from_hs(
        required_number(attrs, "colorHue")?,
        required_number(attrs, "colorSaturation")?,
    )
    .map(|color| color.snapshot())
    .map_err(anyhow::Error::msg)
}

fn set_color(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let request = Value::Object(request.clone());
    let format = light_color::format(&request).map_err(anyhow::Error::msg)?;
    let current = if format == "hs"
        && (request.get("hue").is_none_or(Value::is_null)
            || request.get("saturation").is_none_or(Value::is_null))
    {
        Some(color_snapshot(attrs)?)
    } else {
        None
    };
    let color = light_color::target(&request, current.as_ref()).map_err(anyhow::Error::msg)?;
    attrs.insert("colorHue".into(), json!(color.hue));
    attrs.insert("colorSaturation".into(), json!(color.saturation));
    attrs.insert("colorSnapshot".into(), color.snapshot());
    projected_event(attrs, "state.lightColor")
}

fn patch_light_setting(attrs: &mut Map<String, Value>, request: &Map<String, Value>) -> Result<()> {
    let mut saved = object_map(value_attr(attrs, "turnOn")?)?;
    ensure!(request.keys().any(|k| k != "device"), "Empty light setting");
    if request.contains_key("turnOnBrightness") {
        saved.remove("turnOnBrightnessMode");
    }
    if request.contains_key("turnOnBrightnessMode") {
        saved.remove("turnOnBrightness");
    }
    saved.extend(
        request
            .iter()
            .filter(|(k, _)| k.as_str() != "device")
            .map(|(k, v)| (k.clone(), v.clone())),
    );
    attrs.insert("turnOn".into(), Value::Object(saved));
    Ok(())
}

fn observed_duration(v: &Value) -> Result<()> {
    ensure!(
        v["_type"] == "Duration"
            && matches!(
                v["unit"].as_str(),
                Some("ms" | "sec" | "min" | "hour" | "day")
            )
            && duration_seconds(Some(v)).is_some_and(|n| n.is_finite() && n >= 0.),
        "Invalid duration"
    );
    Ok(())
}

const COVER_ERRORS: [&str; 10] = [
    "obstructed",
    "safetyStop",
    "motorJammed",
    "overheated",
    "positionFailure",
    "interlockActive",
    "maintenanceRequired",
    "powerFault",
    "hardwareFault",
    "otherFault",
];

fn stop_cover_motion(attrs: &mut Map<String, Value>) {
    attrs.insert("coverMotionState".into(), json!("stopped"));
    attrs.insert("coverTarget".into(), Value::Null);
    attrs.insert(
        "coverRemaining".into(),
        json!({"_type":"Duration","unit":"sec","value":0}),
    );
}

fn cover_snapshot(attrs: &Map<String, Value>) -> Result<Map<String, Value>> {
    let mut report = Map::new();
    for (field, attr, choices) in [
        (
            "openingState",
            "coverState",
            &["open", "closed", "partially open"][..],
        ),
        (
            "motionState",
            "coverMotionState",
            &["opening", "closing", "stopped"][..],
        ),
    ] {
        let value = attrs.get(attr).cloned().unwrap_or(Value::Null);
        ensure!(
            value.is_null() || value.as_str().is_some_and(|v| choices.contains(&v)),
            "Invalid cover {field}"
        );
        report.insert(field.into(), value);
    }
    if bool_attr(attrs, "canGetPosition")? {
        let value = attrs.get("coverPosition").cloned().unwrap_or(Value::Null);
        ensure!(
            value.is_null()
                || value
                    .as_f64()
                    .is_some_and(|v| v.is_finite() && (0.0..=100.0).contains(&v)),
            "Invalid cover opening"
        );
        report.insert("opening".into(), value);
    }
    let target = value_attr(attrs, "coverTarget")?;
    if !target.is_null() {
        legacy_validation::number(&target, 0., 100.)?;
    }
    report.insert("targetOpening".into(), target);
    let remaining = value_attr(attrs, "coverRemaining")?;
    if !remaining.is_null() {
        observed_duration(&remaining)?;
    }
    report.insert("remainingTime".into(), remaining);
    let errors = value_attr(attrs, "coverErrors")?;
    for error in errors
        .as_array()
        .ok_or_else(|| anyhow!("Invalid cover errors"))?
    {
        legacy_validation::choice(error, &COVER_ERRORS)?;
    }
    report.insert("errors".into(), errors);
    Ok(report)
}

fn cover_discovery(attrs: &Map<String, Value>) -> Result<Map<String, Value>> {
    let mut states = vec![
        "openingState",
        "motionState",
        "targetOpening",
        "remainingTime",
        "errors",
    ];
    if bool_attr(attrs, "canGetPosition")? {
        states.push("opening");
    }
    object_map(json!({
        "supportedStates": states,
        "supportedSettings": if bool_attr(attrs, "canSetPosition")? { vec!["opening"] } else { vec![] },
        "supportedCommands": ["open", "close", "stop"],
        "requiredSettings": [],
        "openingStates": ["open", "closed", "partially open"],
        "motionStates": ["opening", "closing", "stopped"],
        "reportableErrors":COVER_ERRORS,
        "deviceType": string_attr(attrs,"coverDeviceType")?
    }))
}

fn control_cover(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        request
            .keys()
            .all(|k| ["device", "command", "opening", "transitionDuration"].contains(&k.as_str())),
        "Unsupported cover parameter"
    );
    let target = request
        .get("opening")
        .filter(|v| !v.is_null())
        .map(|v| {
            ensure!(
                bool_attr(attrs, "canSetPosition")?,
                "cover does not support setting opening"
            );
            v.as_f64()
                .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
                .ok_or_else(|| anyhow!("opening must be between 0 and 100"))
        })
        .transpose()?;
    let action = request.get("command").filter(|v| !v.is_null());
    ensure!(
        action.is_none_or(|v| matches!(v.as_str(), Some("open" | "close" | "stop"))),
        "unsupported cover command"
    );
    ensure!(
        target.is_some() || action.is_some(),
        "cover requires command or opening"
    );
    ensure!(
        target.is_none() || action.is_none(),
        "A cover action cannot accompany an opening target"
    );
    if let Some(value) = request.get("transitionDuration").filter(|v| !v.is_null()) {
        ensure!(
            value["_type"] == "Duration"
                && matches!(
                    value["unit"].as_str(),
                    Some("ms" | "sec" | "min" | "hour" | "day")
                )
                && value["value"].as_f64() == Some(0.0),
            "cover does not support transitionDuration; omit or use zero"
        );
        ensure!(
            target.is_some() || matches!(action.and_then(Value::as_str), Some("open" | "close")),
            "transitionDuration requires an opening movement"
        );
    }
    let mut next = attrs.clone();
    if action.and_then(Value::as_str) != Some("stop") {
        let position = target.unwrap_or(if action.and_then(Value::as_str) == Some("open") {
            100.0
        } else {
            0.0
        });
        let state = if position == 0.0 {
            "closed"
        } else if position == 100.0 {
            "open"
        } else {
            "partially open"
        };
        next.insert("coverState".into(), json!(state));
        next.insert("coverPosition".into(), json!(position));
        if next.contains_key("contactState") {
            next.insert(
                "contactState".into(),
                json!(if state == "closed" { "closed" } else { "open" }),
            );
        }
    }
    // This fixture completes immediately. Only injected in-flight observations carry a destination.
    stop_cover_motion(&mut next);
    cover_snapshot(&next)?;
    let outcome = projected_event(&next, "state.cover")?;
    *attrs = next;
    Ok(outcome)
}

fn door_lock(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        request.get("pinCode").is_none_or(Value::is_null),
        "This door lock does not accept operation PINs"
    );
    let command = required_string(request, "command")?;
    ensure!(
        attrs
            .get("remoteOperationState")
            .is_none_or(|v| v != "disabled"),
        "Remote operation is disabled"
    );
    let lock_state = match command.as_str() {
        "lock" => "locked",
        "unlock" => "unlocked",
        "unlatch" => "unlatched",
        _ => return Err(anyhow!("unsupported doorLock command: {}", command)),
    };
    attrs.insert(
        "lockState".to_string(),
        Value::String(lock_state.to_string()),
    );
    let mut result = projected_event(attrs, "state.doorLock")?;
    if attrs.contains_key("lastOperation") {
        let payload = json!({"operation":command,"result":"succeeded","source":"remote"});
        attrs.insert("lastOperation".into(), payload.clone());
        result.events.push(CommandEvent {
            capability: "event.doorLockOperation".into(),
            payload,
        });
    }
    Ok(result)
}

fn fan_state(attrs: &Map<String, Value>) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for (field, key, catalog) in [
        ("mode", "fanMode", Some("reportableFanModes")),
        ("speed", "fanSpeed", None),
        ("windMode", "fanWindMode", Some("reportableFanWindModes")),
        (
            "oscillation",
            "fanOscillation",
            Some("reportableFanOscillationModes"),
        ),
    ] {
        let value = value_attr(attrs, key)?;
        if !value.is_null() {
            if let Some(catalog) = catalog {
                let name = value
                    .as_str()
                    .ok_or_else(|| anyhow!("Invalid fan {field}"))?;
                ensure_in_string_list(attrs, catalog, name)?;
            } else {
                ensure!(
                    value
                        .as_f64()
                        .is_some_and(|n| n.is_finite() && (0.0..=100.0).contains(&n)),
                    "Invalid fan percentage"
                );
            }
        }
        out.insert(field.into(), value);
    }
    Ok(out)
}

fn set_fan(attrs: &mut Map<String, Value>, request: &Map<String, Value>) -> Result<CommandOutcome> {
    ensure!(request.len() == 1, "Specify exactly one fan setting");
    let (field, value) = request.iter().next().unwrap();
    let (key, next) = match field.as_str() {
        "mode" | "oscillation" | "windMode" => {
            let (key, choices) = match field.as_str() {
                "mode" => ("fanMode", "selectableFanModes"),
                "windMode" => ("fanWindMode", "selectableFanWindModes"),
                _ => ("fanOscillation", "selectableFanOscillationModes"),
            };
            let name = value
                .as_str()
                .ok_or_else(|| anyhow!("Fan setting requires a string"))?;
            ensure_in_string_list(attrs, choices, name)?;
            (key, value.clone())
        }
        "speed" => {
            let n = value
                .as_f64()
                .filter(|n| n.is_finite() && (0.0..=100.0).contains(n))
                .ok_or_else(|| anyhow!("Invalid fan percentage"))?;
            ("fanSpeed", json!(n))
        }
        _ => return Err(anyhow!("Unsupported fan setting")),
    };
    let mut updated = attrs.clone();
    updated.insert(key.into(), next);
    let payload = Value::Object(fan_state(&updated)?);
    *attrs = updated;
    Ok(CommandOutcome::with_event("state.fan", payload))
}

fn set_thermostat_mode(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        request.contains_key("hvacMode") != request.contains_key("presetMode"),
        "Select exactly one thermostat mode"
    );
    for field in ["hvacMode", "presetMode"] {
        if let Some(v) = request.get(field) {
            ensure!(v.is_string(), "Invalid thermostat mode");
        }
    }
    if let Some(mode) = request.get("hvacMode").and_then(Value::as_str) {
        ensure_in_string_list(attrs, "selectableHvacModes", mode)?;
        attrs.insert("hvacMode".to_string(), Value::String(mode.to_string()));
        attrs.insert(
            "runningState".to_string(),
            Value::String(if mode == "off" { "off" } else { "idle" }.to_string()),
        );
    }
    if let Some(mode) = request.get("presetMode").and_then(Value::as_str) {
        ensure_in_string_list(attrs, "selectablePresetModes", mode)?;
        attrs.insert("presetMode".to_string(), Value::String(mode.to_string()));
    }
    projected_event(attrs, "state.thermostat")
}

fn set_thermostat_temperature(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    ensure!(
        request.contains_key("coolingSetpoint") || request.contains_key("heatingSetpoint"),
        "Specify a thermostat target"
    );
    for (field, min, max) in [
        (
            "coolingSetpoint",
            "minCoolingSetpoint",
            "maxCoolingSetpoint",
        ),
        (
            "heatingSetpoint",
            "minHeatingSetpoint",
            "maxHeatingSetpoint",
        ),
    ] {
        if let Some(v) = request.get(field) {
            legacy_validation::temperature_range(v, &attrs[min], &attrs[max])?;
        }
    }
    // The simulator's automatic thermostat requires a non-overlapping target pair.
    // Validate the complete resulting pair before changing either stored target.
    let cooling = request
        .get("coolingSetpoint")
        .or_else(|| attrs.get("coolingSetpoint"));
    let heating = request
        .get("heatingSetpoint")
        .or_else(|| attrs.get("heatingSetpoint"));
    let celsius = |field: &str, value: Option<&Value>| -> Result<f64> {
        let value = value.ok_or_else(|| anyhow!("Thermostat {field} is unavailable"))?;
        let number = value
            .get("value")
            .and_then(Value::as_f64)
            .ok_or_else(|| anyhow!("Thermostat {field} must have a numeric value"))?;
        let result = match value.get("unit").and_then(Value::as_str) {
            Some("C") => number,
            Some("F") => (number - 32.0) / 9.0 * 5.0,
            _ => return Err(anyhow!("Thermostat {field} requires C or F units")),
        };
        if !result.is_finite() {
            return Err(anyhow!("Thermostat {field} is not finite"));
        }
        Ok(result)
    };
    let heat = celsius("heatingSetpoint", heating)?;
    let cool = celsius("coolingSetpoint", cooling)?;
    // Unit conversion may differ by a few floating-point rounding bits.
    let tolerance = 4.0 * f64::EPSILON * heat.abs().max(cool.abs()).max(1.0);
    if heat - cool > tolerance {
        return Err(anyhow!(
            "heatingSetpoint ({heat} C) must not exceed coolingSetpoint ({cool} C)"
        ));
    }
    if let Some(value) = request.get("coolingSetpoint") {
        attrs.insert("coolingSetpoint".to_string(), value.clone());
    }
    if let Some(value) = request.get("heatingSetpoint") {
        attrs.insert("heatingSetpoint".to_string(), value.clone());
    }
    projected_event(attrs, "state.thermostat")
}

fn speaker_set_audio_mute(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let command = required_string(request, "command")?;
    let muted = match command.as_str() {
        "mute" => true,
        "unmute" => false,
        _ => return Err(anyhow!("unsupported setAudioMute command: {}", command)),
    };
    attrs.insert("muted".to_string(), Value::Bool(muted));
    let payload = project_state(SPEAKER_MEDIA_BROADCAST_V1, attrs, "state.audioMute")?;
    Ok(CommandOutcome::with_event(
        "state.audioMute",
        Value::Object(payload),
    ))
}

fn speaker_play_url(a: &mut Map<String, Value>, r: &Map<String, Value>) -> Result<CommandOutcome> {
    ensure!(
        !r.contains_key("mediaContent") && !r.contains_key("providerMediaContentId"),
        "Select exactly one media source"
    );
    let url = url::Url::parse(&required_string(r, "url")?)?;
    ensure!(
        matches!(url.scheme(), "http" | "https")
            && url.host_str().is_some_and(|host| {
                let host = host.trim_end_matches('.');
                host != "localhost"
                    && !host.ends_with(".localhost")
                    && !host
                        .trim_matches(['[', ']'])
                        .parse::<std::net::IpAddr>()
                        .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified())
            })
            && url.username().is_empty()
            && url.password().is_none()
            && !url.path().starts_with("/artifact/v1/proxy/"),
        "Expected a direct HTTP(S) media URL"
    );
    legacy_validation::choice(&value_attr(r, "mediaKind")?, &["audio", "video", "image"])?;
    for key in [
        "mimeType",
        "protocolInfo",
        "title",
        "artist",
        "album",
        "thumbnailUrl",
    ] {
        ensure!(
            r.get(key).is_none_or(Value::is_string),
            "Invalid stream {key}"
        );
    }
    ensure!(
        r.get("isLive").is_none_or(Value::is_boolean),
        "Invalid live flag"
    );
    let total = if r.contains_key("duration") {
        let n = duration_seconds(r.get("duration"))
            .filter(|n| n.is_finite() && *n >= 0.)
            .ok_or_else(|| anyhow!("Invalid stream duration"))?;
        n.round()
    } else {
        0.
    };
    let mut track = object_map(json!({"mediaSource":"stream"}))?;
    for key in ["title", "artist", "album"] {
        if let Some(value) = r.get(key) {
            track.insert(key.into(), value.clone());
        }
    }
    a.insert("track".into(), json!(track));
    a.insert("playbackState".into(), json!("playing"));
    a.insert("elapsedTime".into(), json!(0));
    a.insert(
        "totalTime".into(),
        json!(if r.get("isLive") == Some(&Value::Bool(true)) {
            0.
        } else {
            total
        }),
    );
    projected_event(a, "state.mediaPlayback")
}

fn speaker_play_media(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    if request.contains_key("url") {
        return speaker_play_url(attrs, request);
    }
    ensure!(
        request
            .keys()
            .all(|key| ["providerMediaContentId", "mediaContent"].contains(&key.as_str())),
        "Unknown playback field"
    );
    ensure!(
        request.contains_key("providerMediaContentId") != request.contains_key("mediaContent"),
        "Select exactly one media source"
    );
    let title = if request.contains_key("providerMediaContentId") {
        let id = required_string(request, "providerMediaContentId")?;
        ensure!(
            attrs
                .get("mediaItems")
                .and_then(Value::as_array)
                .is_some_and(|items| items
                    .iter()
                    .any(|item| item["providerMediaContentId"] == id && item["canPlay"] == true)),
            "Media item is not playable"
        );
        id
    } else {
        let audio: artifact_api::StoredMediaReference =
            serde_json::from_value(request["mediaContent"].clone())?;
        audio.reference(artifact_api::ArtifactKind::Audio)?;
        // Simulated playback never projects a private reference into the track title.
        "Playground Audio".to_string()
    };
    attrs.insert(
        "playbackState".to_string(),
        Value::String("playing".to_string()),
    );
    attrs.insert("elapsedTime".to_string(), json!(0));
    attrs.insert("totalTime".to_string(), json!(1800));
    attrs.insert(
        "track".to_string(),
        json!({
            "title": title,
            "artist": "Playground",
            "album": "Bench Media",
            "mediaSource": "local"
        }),
    );
    let payload = project_state(SPEAKER_MEDIA_BROADCAST_V1, attrs, "state.mediaPlayback")?;
    Ok(CommandOutcome::with_event(
        "state.mediaPlayback",
        Value::Object(payload),
    ))
}

fn speaker_control_media_playback(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let command = required_string(request, "command")?;
    let state = match command.as_str() {
        "play" | "nextTrack" | "previousTrack" => "playing",
        "pause" => "paused",
        "stop" => "stopped",
        _ => {
            return Err(anyhow!(
                "unsupported controlMediaPlayback command: {}",
                command
            ))
        }
    };
    attrs.insert(
        "playbackState".to_string(),
        Value::String(state.to_string()),
    );
    let payload = project_state(SPEAKER_MEDIA_BROADCAST_V1, attrs, "state.mediaPlayback")?;
    Ok(CommandOutcome::with_event(
        "state.mediaPlayback",
        Value::Object(payload),
    ))
}

fn speaker_broadcast(
    attrs: &mut Map<String, Value>,
    request: &Map<String, Value>,
) -> Result<CommandOutcome> {
    let has_audio = request.contains_key("audio");
    let has_text = request.contains_key("text");
    ensure!(
        has_audio ^ has_text,
        "Broadcast request requires exactly one of audio or text"
    );
    let (next_audio, next_text, title) = if has_audio {
        let audio = request
            .get("audio")
            .and_then(Value::as_object)
            .ok_or_else(|| anyhow!("audio must be an object in broadcast request"))?;
        let uri = required_string(audio, "uri")?;
        ensure!(
            audio.len() == 1
                && uri.starts_with("meowlink://artifact/")
                && uri.len() > "meowlink://artifact/".len(),
            "Audio requires only a Space artifact uri"
        );
        (
            Value::Object(normalized_audio(audio)),
            Value::Null,
            audio_title(audio),
        )
    } else {
        let text = required_string(request, "text")?;
        ensure!(!text.is_empty(), "Broadcast text must not be empty");
        (
            Value::Null,
            Value::String(text.to_string()),
            text.to_string(),
        )
    };
    if let Some(value) = request.get("volume") {
        legacy_validation::number(value, 0., 100.)?;
    }
    if let Some(value) = request.get("priority") {
        ensure!(
            matches!(value.as_str(), Some("low" | "high")),
            "Invalid announcement priority"
        );
    }
    let volume = request.get("volume").and_then(Value::as_f64);
    let priority = request
        .get("priority")
        .and_then(Value::as_str)
        .map(str::to_string);
    attrs.insert("lastAudio".to_string(), next_audio);
    attrs.insert("lastText".to_string(), next_text);
    attrs.insert(
        "lastVolume".to_string(),
        volume.map(Value::from).unwrap_or(Value::Null),
    );
    attrs.insert(
        "lastPriority".to_string(),
        priority.map(Value::String).unwrap_or(Value::Null),
    );
    let count = attrs
        .get("broadcastCount")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        + 1.0;
    attrs.insert("broadcastCount".to_string(), json!(count));
    attrs.insert(
        "playbackState".to_string(),
        Value::String("playing".to_string()),
    );
    attrs.insert("elapsedTime".to_string(), json!(0));
    attrs.insert(
        "totalTime".to_string(),
        json!(duration_seconds(attrs.get("broadcastDuration")).unwrap_or(7.0)),
    );
    attrs.insert(
        "track".to_string(),
        json!({
            "title": title,
            "artist": "Playground",
            "album": "Broadcasts",
            "mediaSource": "announcement"
        }),
    );
    let payload = project_state(SPEAKER_MEDIA_BROADCAST_V1, attrs, "state.mediaPlayback")?;
    Ok(CommandOutcome::with_event(
        "state.mediaPlayback",
        Value::Object(payload),
    ))
}

fn validate_attributes(model_id: &str, attrs: &Map<String, Value>) -> Result<()> {
    ensure_known_model(model_id)?;
    ensure!(
        attrs.get("online").is_some_and(Value::is_boolean),
        "online must be boolean"
    );
    if kitchen_models::supported(model_id) {
        kitchen_models::validate_metadata(model_id, attrs)?;
    }
    for capability in capabilities(model_id)? {
        if (model_id == CAMERA_MEDIA_V1 && is_runtime_media_capability(&capability))
            || requires_selection(&capability)
        {
            continue;
        }
        if capability.starts_with("state.")
            || capability.starts_with("data.")
            || capability.starts_with("event.")
        {
            project_state(model_id, attrs, &capability)?;
        }
    }
    Ok(())
}

fn merge_object(target: &mut Map<String, Value>, overrides: Map<String, Value>) {
    for (key, value) in overrides {
        target.insert(key, value);
    }
}

fn object_map(value: Value) -> Result<Map<String, Value>> {
    value
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow!("expected JSON object"))
}

fn object_attr(attrs: &Map<String, Value>, key: &str) -> Result<Map<String, Value>> {
    attrs
        .get(key)
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| anyhow!("playground attribute {} must be an object", key))
}

fn value_attr(attrs: &Map<String, Value>, key: &str) -> Result<Value> {
    attrs
        .get(key)
        .cloned()
        .ok_or_else(|| anyhow!("playground attribute {} is required", key))
}

fn bool_attr(attrs: &Map<String, Value>, key: &str) -> Result<bool> {
    attrs
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| anyhow!("playground attribute {} must be a bool", key))
}

fn string_attr(attrs: &Map<String, Value>, key: &str) -> Result<String> {
    attrs
        .get(key)
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| anyhow!("playground attribute {} must be a string", key))
}

fn nullable_meter(attrs: &Map<String, Value>, key: &str, nonnegative: bool) -> Result<Value> {
    let value = attrs
        .get(key)
        .ok_or_else(|| anyhow!("{} is required", key))?;
    if value.is_null() {
        return Ok(Value::Null);
    }
    let number = value
        .as_f64()
        .ok_or_else(|| anyhow!("{} must be a number or null", key))?;
    ensure!(
        number.is_finite() && (!nonnegative || number >= 0.0),
        "invalid electrical reading {}",
        key
    );
    Ok(json!(number))
}

fn number_attr(attrs: &Map<String, Value>, key: &str) -> Result<Value> {
    let value = required_number(attrs, key)?;
    Ok(json!(value))
}

fn required_number(map: &Map<String, Value>, key: &str) -> Result<f64> {
    map.get(key)
        .and_then(Value::as_f64)
        .ok_or_else(|| anyhow!("{} must be a number", key))
}

fn required_string(map: &Map<String, Value>, key: &str) -> Result<String> {
    map.get(key)
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .ok_or_else(|| anyhow!("{} must be a string", key))
}

fn copy_payload_field(
    attrs: &mut Map<String, Value>,
    payload: &Map<String, Value>,
    payload_key: &str,
    attr_key: &str,
) -> Result<()> {
    let value = payload
        .get(payload_key)
        .cloned()
        .ok_or_else(|| anyhow!("{} requires {}", payload_key, attr_key))?;
    attrs.insert(attr_key.to_string(), value);
    Ok(())
}

fn copy_optional_payload_fields(
    attrs: &mut Map<String, Value>,
    payload: &Map<String, Value>,
    fields: &[(&str, &str)],
) {
    for (payload_key, attr_key) in fields {
        if let Some(value) = payload.get(*payload_key) {
            attrs.insert((*attr_key).to_string(), value.clone());
        }
    }
}

fn projected_event(attrs: &Map<String, Value>, capability: &'static str) -> Result<CommandOutcome> {
    let payload = project_state("", attrs, capability)?;
    Ok(CommandOutcome::with_event(
        capability,
        Value::Object(payload),
    ))
}

fn ensure_in_string_list(attrs: &Map<String, Value>, key: &str, value: &str) -> Result<()> {
    let values = attrs
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("Missing options: {key}"))?;
    ensure!(
        values
            .iter()
            .all(|v| v.as_str().is_some_and(|s| !s.is_empty())),
        "Invalid options: {key}"
    );
    if values.iter().any(|item| item.as_str() == Some(value)) {
        return Ok(());
    }
    Err(anyhow!("{} does not support value {}", key, value))
}

fn temperature(value: f64, unit: &str) -> Value {
    json!({
        "_type": "Temperature",
        "value": value,
        "unit": unit
    })
}

fn normalized_audio(audio: &Map<String, Value>) -> Map<String, Value> {
    Map::from_iter([("uri".into(), audio["uri"].clone())])
}

fn audio_title(_audio: &Map<String, Value>) -> String {
    "Audio announcement".into()
}

fn duration_seconds(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => parse_duration_seconds(text),
        Value::Object(map) => {
            let raw = map.get("value")?.as_f64()?;
            let unit = map.get("unit")?.as_str()?;
            duration_unit_multiplier(unit).map(|multiplier| raw * multiplier)
        }
        _ => None,
    }
}

fn parse_duration_seconds(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let split_at = trimmed
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.'))
        .unwrap_or(trimmed.len());
    let value = trimmed.get(..split_at)?.parse::<f64>().ok()?;
    let unit = trimmed.get(split_at..)?.trim();
    duration_unit_multiplier(unit).map(|multiplier| value * multiplier)
}

fn duration_unit_multiplier(unit: &str) -> Option<f64> {
    match unit {
        "ms" | "millisecond" | "milliseconds" => Some(0.001),
        "s" | "sec" | "second" | "seconds" => Some(1.0),
        "min" | "minute" | "minutes" => Some(60.0),
        "h" | "hr" | "hour" | "hours" => Some(3600.0),
        "day" => Some(86400.0),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_requests_preserve_dimming_and_complete_colors_do_not_depend_on_unknown_feedback() {
        let model = LIGHT_RGB_DIMMER_V1;
        let mut attrs = default_attributes(model).unwrap();
        attrs.insert("colorHue".into(), Value::Null);
        assert_eq!(
            project_state(model, &attrs, "state.lightColor").unwrap(),
            light_color::unknown().as_object().unwrap().clone()
        );
        assert!(handle_command(
            model,
            &mut attrs,
            "command.setLightColor",
            json!({"saturation":50}).as_object().unwrap()
        )
        .is_err());
        let brightness = attrs.get("brightness").cloned();
        for req in [
            json!({"red":64,"green":0,"blue":0}),
            json!({"red":255,"green":0,"blue":0}),
            json!({"x":0.75,"y":0.2}),
        ] {
            handle_command(
                model,
                &mut attrs,
                "command.setLightColor",
                req.as_object().unwrap(),
            )
            .unwrap();
            assert_eq!(attrs.get("brightness").cloned(), brightness);
            let report = project_state(model, &attrs, "state.lightColor").unwrap();
            assert_eq!(report.len(), 7);
            if req.get("x").is_some() {
                assert_eq!(report["x"], 0.75);
                assert_eq!(report["y"], 0.2);
            } else {
                assert_eq!(report["red"], 255.0);
                assert_eq!(report["hue"], 0.0);
            }
        }
        let before = attrs.clone();
        assert!(handle_command(
            model,
            &mut attrs,
            "command.setLightColor",
            json!({"hue":120,"transitionDuration":{"_type":"Duration","value":1,"unit":"ms"}})
                .as_object()
                .unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
        assert_eq!(
            project_discovery(model, &attrs, "state.lightColor", "$f1").unwrap()["supportedStates"],
            json!(["hs", "rgb", "xy"])
        );
    }

    #[test]
    fn door_lock_inventory_discovery_commands_and_state_share_the_new_contract() {
        let mut attrs = default_attributes(LOCK_DEADBOLT_V1).unwrap();
        let caps = capabilities(LOCK_DEADBOLT_V1).unwrap();
        assert!(caps.contains(&"data.doorLockAttributes".to_string()));
        assert!(!caps
            .iter()
            .any(|s| s == "state.lock" || s == "command.lockUnlock"));
        let facts = project_discovery(LOCK_DEADBOLT_V1, &attrs, "state.doorLock", "$f1").unwrap();
        assert_eq!(
            facts,
            object_map(json!({
                "supportedCommands": ["lock", "unlock", "unlatch"],
                "reportableSoundVolumes": ["silent", "low", "medium", "high"],
                "pinCodeRequirement": "unsupported"
            }))
            .unwrap()
        );
        assert_eq!(
            project_state(LOCK_DEADBOLT_V1, &attrs, "data.doorLockAttributes").unwrap(),
            facts
        );
        for (action, state) in [
            ("lock", "locked"),
            ("unlock", "unlocked"),
            ("unlatch", "unlatched"),
        ] {
            let outcome = handle_command(
                LOCK_DEADBOLT_V1,
                &mut attrs,
                "command.doorLock",
                &object_map(json!({"command":action})).unwrap(),
            )
            .unwrap();
            assert_eq!(outcome.events[0].payload["lockState"], state);
            assert_eq!(outcome.events[0].capability, "state.doorLock");
        }
        let before = attrs.clone();
        assert!(handle_command(
            LOCK_DEADBOLT_V1,
            &mut attrs,
            "command.doorLock",
            &object_map(json!({"command":"unlock","pinCode":"0012"})).unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
    }

    #[test]
    fn cover_stop_retains_position_and_does_not_move_the_simulated_device() {
        for model in [COVER_SHADE_V1, COVER_GARAGE_DOOR_V1] {
            let mut attrs = default_attributes(model).unwrap();
            let discovery =
                project_discovery(model, &attrs, "command.coverControl", "$f1").unwrap();
            assert_eq!(
                discovery["supportedCommands"],
                json!(["open", "close", "stop"])
            );
            for (position, state) in [(0, "closed"), (35, "partially open"), (100, "open")] {
                attrs.insert("coverPosition".into(), json!(position));
                attrs.insert("coverState".into(), json!(state));
                attrs.insert("coverMotionState".into(), json!("closing"));
                let outcome = handle_command(
                    model,
                    &mut attrs,
                    "command.coverControl",
                    &object_map(json!({"command":"stop"})).unwrap(),
                )
                .unwrap();
                assert_eq!(attrs["coverPosition"].as_f64(), Some(f64::from(position)));
                assert_eq!(
                    outcome.events[0].payload["opening"].as_f64(),
                    Some(f64::from(position))
                );
                assert_eq!(outcome.events[0].payload["openingState"], json!(state));
                assert_eq!(outcome.events[0].payload["motionState"], "stopped");
            }
            let before = attrs["coverPosition"].as_f64();
            assert!(handle_command(
                model,
                &mut attrs,
                "command.coverControl",
                &object_map(json!({"command":"stop","opening":0})).unwrap(),
            )
            .is_err());
            assert_eq!(attrs["coverPosition"].as_f64(), before);
            let before = attrs.clone();
            for request in [
                json!({"command":"open","opening":101}),
                json!({"command":"open","tiltPosition":50}),
                json!({"command":"open","transitionDuration":{"_type":"Duration","value":1,"unit":"sec"}}),
            ] {
                assert!(handle_command(
                    model,
                    &mut attrs,
                    "command.coverControl",
                    &object_map(request).unwrap()
                )
                .is_err());
                assert_eq!(attrs, before);
            }
        }
    }

    #[test]
    fn cover_snapshots_and_discovery_preserve_independent_feedback_and_reject_old_inputs() {
        for model in [COVER_SHADE_V1, COVER_GARAGE_DOOR_V1] {
            let mut attrs = default_attributes(model).unwrap();
            assert!(capabilities(model)
                .unwrap()
                .contains(&"data.coverAttributes".into()));
            assert!(!capabilities(model)
                .unwrap()
                .contains(&"command.controlCover".into()));
            assert_eq!(
                project_state(model, &attrs, "data.coverAttributes").unwrap(),
                project_discovery(model, &attrs, "state.cover", "$f1").unwrap()
            );
            let payload = object_map(
                json!({"openingState":"partially open","motionState":"closing","opening":35.5,"targetOpening":0,"remainingTime":{"_type":"Duration","unit":"sec","value":4},"errors":[]}),
            )
            .unwrap();
            apply_observed_payload(model, &mut attrs, "state.cover", &payload).unwrap();
            assert_eq!(
                project_state(model, &attrs, "state.cover").unwrap(),
                payload
            );
            let cleared =
                object_map(json!({"openingState":null,"motionState":null,"opening":null,"targetOpening":null,"remainingTime":null,"errors":[]})).unwrap();
            apply_observed_payload(model, &mut attrs, "state.cover", &cleared).unwrap();
            assert_eq!(
                project_state(model, &attrs, "state.cover").unwrap(),
                cleared
            );
            let outcome = handle_command(model, &mut attrs, "command.coverControl", &object_map(json!({"opening":52.25,"transitionDuration":{"_type":"Duration","unit":"ms","value":0}})).unwrap()).unwrap();
            assert_eq!(
                outcome.events[0].payload,
                json!({"openingState":"partially open","motionState":"stopped","opening":52.25,"targetOpening":null,"remainingTime":{"_type":"Duration","unit":"sec","value":0},"errors":[]})
            );
            let before = attrs.clone();
            for request in [
                json!({"position":20}),
                json!({"command":"open","opening":20}),
                json!({"command":"open","latchState":"unlatched"}),
                json!({"command":"open","tiltOpening":20}),
                json!({"command":"open","speed":"high"}),
                json!({"command":"open","positionTransitionDuration":0}),
            ] {
                assert!(handle_command(
                    model,
                    &mut attrs,
                    "command.coverControl",
                    request.as_object().unwrap()
                )
                .is_err());
                assert_eq!(attrs, before);
            }
            assert!(apply_observed_payload(
                model,
                &mut attrs,
                "state.cover",
                &object_map(json!({"opening":101,"motionState":"opening"})).unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
            attrs.insert("canGetPosition".into(), json!(false));
            let facts = project_discovery(model, &attrs, "state.cover", "$f1").unwrap();
            assert_eq!(
                facts["supportedStates"],
                json!([
                    "openingState",
                    "motionState",
                    "targetOpening",
                    "remainingTime",
                    "errors"
                ])
            );
            assert_eq!(facts["supportedSettings"], json!(["opening"]));
            assert!(!project_state(model, &attrs, "state.cover")
                .unwrap()
                .contains_key("opening"));
        }
    }

    #[test]
    fn button_catalog_and_events_use_the_canonical_contract() {
        let device = normalize_instance(DeviceInstance {
            id: "button".into(),
            display_name: "Button".into(),
            model_id: BUTTON_SCENE_V1.into(),
            attributes: object_map(json!({"supportedPressTypes": ["single", "double"]})).unwrap(),
        })
        .unwrap();
        let mut attrs = device.attributes;
        let catalog =
            project_discovery(BUTTON_SCENE_V1, &attrs, "event.buttonPress", "$f1").unwrap();
        assert_eq!(
            catalog,
            object_map(json!({"supportedPressTypes": ["single", "double"]})).unwrap()
        );
        let payload = object_map(json!({"occurred": true, "pressedType": "double"})).unwrap();
        apply_observed_payload(BUTTON_SCENE_V1, &mut attrs, "event.buttonPress", &payload).unwrap();
        assert_eq!(
            project_state(BUTTON_SCENE_V1, &attrs, "event.buttonPress").unwrap(),
            payload
        );
        assert_eq!(
            project_discovery(BUTTON_SCENE_V1, &attrs, "event.buttonPress", "$f1").unwrap(),
            catalog
        );
        attrs.remove("supportedPressTypes");
        assert!(project_discovery(BUTTON_SCENE_V1, &attrs, "event.buttonPress", "$f1").is_err());
    }

    #[test]
    fn configurable_lock_keeps_feedback_alarm_and_control_independent() {
        let model = LOCK_CONFIGURABLE_V1;
        let mut attrs = default_attributes(model).unwrap();
        let alarm = "event.doorLockAlarm";
        assert!(!exposes_capability(LOCK_DEADBOLT_V1, alarm));
        let facts = project_discovery(model, &attrs, alarm, "$f1").unwrap();
        let before = attrs.clone();
        for kind in facts["reportableAlarms"].as_array().unwrap() {
            let r = object_map(json!({"alarm":kind})).unwrap();
            apply_observed_payload(model, &mut attrs, alarm, &r).unwrap();
            assert_eq!(project_state(model, &attrs, alarm).unwrap(), r);
        }
        assert!(apply_observed_payload(
            model,
            &mut attrs,
            alarm,
            &object_map(json!({"alarm":"invalidCredential"})).unwrap()
        )
        .is_err());
        assert_eq!(attrs["lastOperation"], before["lastOperation"]);
        assert_eq!(attrs["lockState"], before["lockState"]);
        let result = handle_command(
            model,
            &mut attrs,
            "command.doorLockSetting",
            &object_map(json!({"privacyButton":"enabled"})).unwrap(),
        )
        .unwrap();
        assert_eq!(result.events.len(), 1);
        assert_eq!(attrs["privacyButton"], "enabled");
        assert_eq!(attrs["lockSoundVolume"], before["lockSoundVolume"]);
        apply_observed_payload(
            model,
            &mut attrs,
            "state.doorLock",
            &object_map(json!({"remoteOperationState":"disabled"})).unwrap(),
        )
        .unwrap();
        assert!(handle_command(
            model,
            &mut attrs,
            "command.doorLock",
            &object_map(json!({"command":"unlock"})).unwrap()
        )
        .is_err());
        assert_eq!(attrs["lockState"], "locked");
        assert_eq!(attrs["operatingMode"], "normal");
        let previous = attrs.clone();
        assert!(handle_command(
            model,
            &mut attrs,
            "command.doorLockSetting",
            &object_map(json!({"soundVolume":"low","privacyButton":true})).unwrap()
        )
        .is_err());
        assert_eq!(attrs, previous);
    }

    #[test]
    fn thermostat_patch_changes_effective_bounds_only_and_rejects_partial_failures() {
        let model = THERMOSTAT_FAN_V1;
        let mut attrs = default_attributes(model).unwrap();
        let command = "command.thermostatSetting";
        let patch = |v| object_map(v).unwrap();
        handle_command(model,&mut attrs,command,&patch(json!({"heatingUpperLimit":temperature(23.,"C"),"unoccupiedHeatingSetpoint":temperature(59.,"F")}))).unwrap();
        let facts = project_discovery(model, &attrs, command, "$f1").unwrap();
        assert_eq!(facts["hardwareMaxHeatingSetpoint"], temperature(32., "C"));
        assert_eq!(facts["maxHeatingSetpoint"], temperature(23., "C"));
        assert_eq!(attrs["heatingSetpoint"], temperature(20., "C"));
        assert_eq!(attrs["displayTemperatureUnit"], "celsius");
        let previous = attrs.clone();
        for invalid in [
            json!({}),
            json!({"heatingUpperLimit":temperature(35.,"C")}),
            json!({"displayTemperatureUnit":"fahrenheit","heatingLowerLimit":temperature(19.,"C")}),
            json!({"unoccupiedHeatingSetpoint":temperature(23.,"C"),"unoccupiedCoolingSetpoint":temperature(20.,"C")}),
        ] {
            assert!(handle_command(model, &mut attrs, command, &patch(invalid)).is_err());
            assert_eq!(attrs, previous);
        }
        apply_observed_payload(
            model,
            &mut attrs,
            "state.thermostat",
            &patch(
                json!({"occupancyState":"unoccupied","errors":["fanFault","outdoorSensorFault"]}),
            ),
        )
        .unwrap();
        assert_eq!(attrs["errors"], json!(["fanFault", "outdoorSensorFault"]));
    }

    #[test]
    fn thermostat_owns_measured_temperature_independently_of_targets() {
        let mut attrs = default_attributes(THERMOSTAT_FAN_V1).unwrap();
        let before = project_state(THERMOSTAT_FAN_V1, &attrs, "state.thermostat").unwrap();
        assert!(!before.contains_key("currentTemperature"));
        assert!(!before.contains_key("runningMode"));
        assert_eq!(before["runningState"], "idle");
        let facts =
            project_discovery(THERMOSTAT_FAN_V1, &attrs, "state.thermostat", "$f1").unwrap();
        assert!(facts["supportedStates"]
            .as_array()
            .unwrap()
            .contains(&json!("temperature")));
        assert!(facts["supportedSettings"]
            .as_array()
            .unwrap()
            .contains(&json!("coolingSetpoint")));
        assert!(!capabilities(THERMOSTAT_FAN_V1)
            .unwrap()
            .contains(&"state.temperature".to_string()));
        attrs.insert("temperature".into(), temperature(19.0, "C"));
        let after = project_state(THERMOSTAT_FAN_V1, &attrs, "state.thermostat").unwrap();
        assert_eq!(after["temperature"], temperature(19.0, "C"));
        assert_eq!(after["coolingSetpoint"], before["coolingSetpoint"]);
        assert_eq!(after["heatingSetpoint"], before["heatingSetpoint"]);
        handle_command(
            THERMOSTAT_FAN_V1,
            &mut attrs,
            "command.setThermostatMode",
            &object_map(json!({"hvacMode":"auto"})).unwrap(),
        )
        .unwrap();
        assert_eq!(
            project_state(THERMOSTAT_FAN_V1, &attrs, "state.thermostat").unwrap()["runningState"],
            "idle"
        );
    }

    #[test]
    fn thermostat_rejects_crossed_targets_before_mutating_state() {
        for request in [
            json!({"heatingSetpoint":temperature(25.0,"C"),"coolingSetpoint":temperature(20.0,"C")}),
            json!({"heatingSetpoint":temperature(26.0,"C")}),
            json!({"coolingSetpoint":temperature(19.0,"C")}),
            json!({"heatingSetpoint":temperature(78.8,"F"),"coolingSetpoint":temperature(25.0,"C")}),
            json!({"heatingSetpoint":temperature(20.430000001,"C"),"coolingSetpoint":temperature(68.774,"F")}),
        ] {
            let mut attrs = default_attributes(THERMOSTAT_FAN_V1).unwrap();
            let before = attrs.clone();
            let result = handle_command(
                THERMOSTAT_FAN_V1,
                &mut attrs,
                "command.setThermostatTemperature",
                &object_map(request).unwrap(),
            );
            assert!(result.is_err(), "crossed targets must fail");
            assert_eq!(attrs, before, "rejection must leave both targets unchanged");
        }
    }

    #[test]
    fn thermostat_single_target_preserves_the_other_target_and_accepts_equal_temperatures() {
        let mut attrs = default_attributes(THERMOSTAT_FAN_V1).unwrap();
        let old_cooling = attrs["coolingSetpoint"].clone();
        let outcome = handle_command(
            THERMOSTAT_FAN_V1,
            &mut attrs,
            "command.setThermostatTemperature",
            &object_map(json!({"heatingSetpoint":temperature(77.0,"F")})).unwrap(),
        )
        .unwrap();
        assert_eq!(attrs["coolingSetpoint"], old_cooling);
        assert_eq!(attrs["heatingSetpoint"], temperature(77.0, "F"));
        assert_eq!(
            outcome.events[0].payload["heatingSetpoint"],
            temperature(77.0, "F")
        );
        for (heating, cooling) in [
            (temperature(20.43, "C"), temperature(68.774, "F")),
            (temperature(68.774, "F"), temperature(20.43, "C")),
        ] {
            handle_command(
                THERMOSTAT_FAN_V1,
                &mut attrs,
                "command.setThermostatTemperature",
                &object_map(json!({"heatingSetpoint":heating,"coolingSetpoint":cooling})).unwrap(),
            )
            .unwrap();
        }
    }

    #[test]
    fn thermostat_coupled_validation_requires_known_valid_target_units() {
        for other in [Value::Null, json!({"value":20,"unit":"K"}), json!("20C")] {
            let mut attrs = default_attributes(THERMOSTAT_FAN_V1).unwrap();
            attrs.insert("heatingSetpoint".into(), other);
            let before = attrs.clone();
            assert!(handle_command(
                THERMOSTAT_FAN_V1,
                &mut attrs,
                "command.setThermostatTemperature",
                &object_map(json!({"coolingSetpoint":temperature(22.0,"C")})).unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        let mut attrs = default_attributes(THERMOSTAT_FAN_V1).unwrap();
        attrs.insert("heatingSetpoint".into(), Value::Null);
        assert!(handle_command(THERMOSTAT_FAN_V1, &mut attrs,
            "command.setThermostatTemperature",
            &object_map(json!({"heatingSetpoint":temperature(20.0,"C"),"coolingSetpoint":temperature(22.0,"C")})).unwrap()).is_ok());
    }

    #[test]
    fn partial_rgb_preserves_the_other_component_and_validates_before_mutation() {
        let model = LIGHT_RGB_DIMMER_V1;
        let mut attrs = default_attributes(model).unwrap();
        attrs.insert("colorHue".into(), json!(35));
        attrs.insert("colorSaturation".into(), json!(70));
        for (request, expected) in [
            (json!({"hue":120.5}), json!({"hue":120.5,"saturation":70.0})),
            (
                json!({"saturation":0}),
                json!({"hue":120.5,"saturation":0.0}),
            ),
        ] {
            handle_command(
                model,
                &mut attrs,
                "command.setLightColor",
                request.as_object().unwrap(),
            )
            .unwrap();
            assert_eq!(
                json!(project_state(model, &attrs, "state.lightColor").unwrap()),
                light_color::from_hs(
                    expected["hue"].as_f64().unwrap(),
                    expected["saturation"].as_f64().unwrap()
                )
                .unwrap()
                .snapshot()
            );
        }
        for request in [
            json!({}),
            json!({"hue":null}),
            json!({"hue":10,"saturation":-1}),
            json!({"hue":361}),
        ] {
            let before = attrs.clone();
            assert!(handle_command(
                model,
                &mut attrs,
                "command.setLightColor",
                request.as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        attrs.insert("colorHue".into(), Value::Null);
        let before = attrs.clone();
        assert!(handle_command(
            model,
            &mut attrs,
            "command.setLightColor",
            json!({"saturation":20}).as_object().unwrap()
        )
        .is_err());
        assert_eq!(attrs, before);
    }

    #[test]
    fn fan_atomic_settings_preserve_other_fields_unknowns_and_validate_before_mutation() {
        let mut attrs = default_attributes(FAN_PURIFIER_V1).unwrap();
        let before = attrs.clone();
        for req in [
            json!({}),
            json!({"speed":101}),
            json!({"speed":"50"}),
            json!({"speed":50,"mode":"auto"}),
            json!({"oscillation":"other"}),
            json!({"windMode":"other"}),
        ] {
            assert!(handle_command(
                FAN_PURIFIER_V1,
                &mut attrs,
                "command.setFan",
                req.as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
        let out = handle_command(
            FAN_PURIFIER_V1,
            &mut attrs,
            "command.setFan",
            json!({"oscillation":"on"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(out.events[0].payload["oscillation"], "on");
        let out = handle_command(
            FAN_PURIFIER_V1,
            &mut attrs,
            "command.setFan",
            json!({"windMode":"natural"}).as_object().unwrap(),
        )
        .unwrap();
        assert_eq!(out.events[0].payload["windMode"], "natural");
        assert_eq!(out.events[0].payload["oscillation"], "on");
        assert_eq!(attrs["fanMode"], before["fanMode"]);
        assert_eq!(attrs["fanSpeed"], before["fanSpeed"]);
        apply_observed_payload(
            FAN_PURIFIER_V1,
            &mut attrs,
            "state.fan",
            json!({"speed":null}).as_object().unwrap(),
        )
        .unwrap();
        assert!(project_state(FAN_PURIFIER_V1, &attrs, "state.fan").unwrap()["speed"].is_null());
    }

    #[test]
    fn feedback_catalogs_do_not_expand_selectable_modes_or_block_valid_observations() {
        for (model, state_cap, command_cap, state_key, attribute, reportable, selectable) in [
            (
                FAN_PURIFIER_V1,
                "state.fan",
                "command.setFan",
                "mode",
                "fanMode",
                "reportableFanModes",
                "selectableFanModes",
            ),
            (
                THERMOSTAT_FAN_V1,
                "state.thermostat",
                "command.setThermostatMode",
                "hvacMode",
                "hvacMode",
                "reportableHvacModes",
                "selectableHvacModes",
            ),
        ] {
            let mut attrs = default_attributes(model).unwrap();
            attrs.insert(reportable.into(), json!(["auto", "local-only"]));
            attrs.insert(selectable.into(), json!(["auto"]));
            attrs.insert(attribute.into(), json!("local-only"));
            assert_eq!(
                project_state(model, &attrs, state_cap).unwrap()[state_key],
                "local-only"
            );
            let facts = project_discovery(model, &attrs, state_cap, "$f1").unwrap();
            let suffix = if state_key == "mode" {
                "Modes"
            } else {
                "HvacModes"
            };
            assert_eq!(
                facts[&format!("reportable{suffix}")],
                json!(["auto", "local-only"])
            );
            assert_eq!(facts[&format!("selectable{suffix}")], json!(["auto"]));
            let before = attrs.clone();
            assert!(handle_command(
                model,
                &mut attrs,
                command_cap,
                json!({state_key:"local-only"}).as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
            assert!(handle_command(
                model,
                &mut attrs,
                command_cap,
                json!({state_key:"auto"}).as_object().unwrap()
            )
            .is_ok());
        }
    }

    #[test]
    fn immutable_catalogs_survive_device_controls() {
        for (model, capability, command, request) in [
            (
                LIGHT_RGB_DIMMER_V1,
                "state.lightColorTemperature",
                "command.setLightColorTemperature",
                json!({"colorTemperature": 5000}),
            ),
            (
                COVER_SHADE_V1,
                "state.cover",
                "command.coverControl",
                json!({"command": "open"}),
            ),
            (
                FAN_PURIFIER_V1,
                "state.fan",
                "command.setFan",
                json!({"mode": "turbo"}),
            ),
            (
                THERMOSTAT_FAN_V1,
                "state.thermostat",
                "command.setThermostatMode",
                json!({"hvacMode": "heat"}),
            ),
            (
                THERMOSTAT_FAN_V1,
                "state.thermostat",
                "command.setThermostatMode",
                json!({"hvacMode": "cool"}),
            ),
            (
                THERMOSTAT_FAN_V1,
                "state.thermostat",
                "command.setThermostatMode",
                json!({"hvacMode": "off"}),
            ),
        ] {
            let mut attrs = default_attributes(model).unwrap();
            let before = project_discovery(model, &attrs, capability, "$f1").unwrap();
            handle_command(model, &mut attrs, command, &object_map(request).unwrap()).unwrap();
            assert_eq!(
                project_discovery(model, &attrs, capability, "$f1").unwrap(),
                before,
                "{model}: {command}"
            );
        }
        for (model, capability, payload) in [
            (AIR_MONITOR_V1, "state.airComposition", json!({"pm25": 90})),
            (
                SECURITY_SYSTEM_V1,
                "state.securitySystem",
                json!({"state": "armedAway"}),
            ),
        ] {
            let mut attrs = default_attributes(model).unwrap();
            let before = project_discovery(model, &attrs, capability, "$f1").unwrap();
            apply_observed_payload(model, &mut attrs, capability, &object_map(payload).unwrap())
                .unwrap();
            assert_eq!(
                project_discovery(model, &attrs, capability, "$f1").unwrap(),
                before
            );
        }
    }

    #[test]
    fn speaker_defaults_project_basic_state() {
        let attrs = default_attributes(SPEAKER_MEDIA_BROADCAST_V1).unwrap();
        assert_eq!(
            project_state(SPEAKER_MEDIA_BROADCAST_V1, &attrs, "state.audioVolume")
                .unwrap()
                .get("volume")
                .and_then(Value::as_f64),
            Some(35.0)
        );
        assert_eq!(
            project_state(SPEAKER_MEDIA_BROADCAST_V1, &attrs, "state.audioMute")
                .unwrap()
                .get("state")
                .and_then(Value::as_str),
            Some("unmute")
        );
    }

    #[test]
    fn speaker_commands_mutate_canonical_attributes() {
        let mut attrs = default_attributes(SPEAKER_MEDIA_BROADCAST_V1).unwrap();
        handle_command(
            SPEAKER_MEDIA_BROADCAST_V1,
            &mut attrs,
            "command.setAudioVolume",
            &object_map(json!({ "volume": 22 })).unwrap(),
        )
        .unwrap();
        handle_command(
            SPEAKER_MEDIA_BROADCAST_V1,
            &mut attrs,
            "command.setAudioMute",
            &object_map(json!({ "command": "mute" })).unwrap(),
        )
        .unwrap();
        handle_command(
            SPEAKER_MEDIA_BROADCAST_V1,
            &mut attrs,
            "command.playMedia",
            &object_map(json!({ "providerMediaContentId": "playlist:dinner" })).unwrap(),
        )
        .unwrap();

        assert_eq!(attrs.get("volume").and_then(Value::as_f64), Some(22.0));
        assert_eq!(attrs.get("muted").and_then(Value::as_bool), Some(true));
        assert_eq!(
            attrs
                .get("track")
                .and_then(Value::as_object)
                .and_then(|track| track.get("title"))
                .and_then(Value::as_str),
            Some("playlist:dinner")
        );
    }

    #[test]
    fn broadcast_supports_audio_and_text_and_rejects_ambiguous_requests() {
        let mut attrs = default_attributes(SPEAKER_MEDIA_BROADCAST_V1).unwrap();
        let meta = project_state(
            SPEAKER_MEDIA_BROADCAST_V1,
            &attrs,
            "data.broadcastAttributes",
        )
        .unwrap();
        assert_eq!(meta["supportedInputs"], json!(["audio", "text"]));
        assert_eq!(meta["supportedSettings"], json!(["volume", "priority"]));
        assert_eq!(meta["selectablePriorities"], json!(["low", "high"]));

        let outcome = handle_command(
            SPEAKER_MEDIA_BROADCAST_V1,
            &mut attrs,
            "command.broadcast",
            &object_map(json!({
                "audio": {
                    "uri": "meowlink://artifact/audio/dinner"
                },
                "volume": 64,
                "priority": "high"
            }))
            .unwrap(),
        )
        .unwrap();

        assert_eq!(outcome.events.len(), 2);
        assert_eq!(
            attrs.get("broadcastCount").and_then(Value::as_f64),
            Some(1.0)
        );
        assert_eq!(attrs.get("lastVolume").and_then(Value::as_f64), Some(64.0));
        assert_eq!(
            attrs.get("lastPriority").and_then(Value::as_str),
            Some("high")
        );
        assert_eq!(
            attrs
                .get("lastAudio")
                .and_then(Value::as_object)
                .and_then(|audio| audio.get("uri"))
                .and_then(Value::as_str),
            Some("meowlink://artifact/audio/dinner")
        );
        assert_eq!(attrs.get("lastText"), Some(&Value::Null));
        assert_eq!(
            project_state(SPEAKER_MEDIA_BROADCAST_V1, &attrs, "state.mediaPlayback")
                .unwrap()
                .get("state")
                .and_then(Value::as_str),
            Some("playing")
        );

        let text_outcome = handle_command(
            SPEAKER_MEDIA_BROADCAST_V1,
            &mut attrs,
            "command.broadcast",
            &object_map(json!({
                "text": "Dinner is ready",
                "priority": "low"
            }))
            .unwrap(),
        )
        .unwrap();
        assert_eq!(text_outcome.events.len(), 2);
        assert_eq!(
            attrs.get("broadcastCount").and_then(Value::as_f64),
            Some(2.0)
        );
        assert_eq!(attrs.get("lastAudio"), Some(&Value::Null));
        assert_eq!(
            attrs.get("lastText").and_then(Value::as_str),
            Some("Dinner is ready")
        );
        assert_eq!(
            attrs.get("lastPriority").and_then(Value::as_str),
            Some("low")
        );
        assert_eq!(
            attrs
                .get("track")
                .and_then(Value::as_object)
                .and_then(|track| track.get("title"))
                .and_then(Value::as_str),
            Some("Dinner is ready")
        );

        let before = attrs.clone();
        for invalid in [
            json!({}),
            json!({"text": ""}),
            json!({"audio": {"uri": "meowlink://artifact/a"}, "text": "both"}),
            json!({"text": "ok", "priority": "urgent"}),
        ] {
            assert!(handle_command(
                SPEAKER_MEDIA_BROADCAST_V1,
                &mut attrs,
                "command.broadcast",
                &object_map(invalid).unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
    }

    #[test]
    fn observed_payload_updates_canonical_attributes() {
        let mut attrs = default_attributes(LIGHT_RGB_DIMMER_V1).unwrap();
        apply_observed_payload(
            LIGHT_RGB_DIMMER_V1,
            &mut attrs,
            "state.lightColor",
            &object_map(json!({
                "hue": 180,
                "saturation": 60
            }))
            .unwrap(),
        )
        .unwrap();

        assert_eq!(attrs.get("colorHue").and_then(Value::as_f64), Some(180.0));
        assert_eq!(
            attrs.get("colorSaturation").and_then(Value::as_f64),
            Some(60.0)
        );
        assert_eq!(
            project_state(LIGHT_RGB_DIMMER_V1, &attrs, "state.lightColor")
                .unwrap()
                .get("hue")
                .and_then(Value::as_f64),
            Some(180.0)
        );
    }

    #[test]
    fn light_and_power_on_off_stay_isolated_by_model() {
        let mut light = default_attributes(LIGHT_RGB_DIMMER_V1).unwrap();
        let outcome = handle_command(
            LIGHT_RGB_DIMMER_V1,
            &mut light,
            "command.lightOnOff",
            json!({"command": "on"}).as_object().unwrap(),
        )
        .unwrap();
        assert!(outcome
            .events
            .iter()
            .any(|e| e.capability == "state.lightOnOff"));
        assert!(handle_command(
            LIGHT_RGB_DIMMER_V1,
            &mut light,
            "command.powerOnOff",
            json!({"command": "off"}).as_object().unwrap(),
        )
        .is_err());

        for model in [PLUG_ENERGY_V1, FAN_PURIFIER_V1] {
            let mut device = default_attributes(model).unwrap();
            let outcome = handle_command(
                model,
                &mut device,
                "command.powerOnOff",
                json!({"command": "on"}).as_object().unwrap(),
            )
            .unwrap();
            assert!(outcome
                .events
                .iter()
                .any(|e| e.capability == "state.powerOnOff"));
            assert!(handle_command(
                model,
                &mut device,
                "command.lightOnOff",
                json!({"command": "off"}).as_object().unwrap(),
            )
            .is_err());
        }
    }
    #[test]
    fn both_air_sensor_contracts_keep_their_own_catalogs_states_and_updates() {
        for model in [AIR_MONITOR_V1, FAN_PURIFIER_V1] {
            let mut attrs = default_attributes(model).unwrap();
            let catalog = project_capability_data(model, &attrs).unwrap();
            for cap in ["airComposition", "airQuality"] {
                let state_id = format!("state.{cap}");
                let data_id = format!("data.{cap}Attributes");
                assert!(exposes_capability(model, &state_id));
                assert!(exposes_capability(model, &data_id));
                assert_eq!(
                    catalog[&data_id]["states"],
                    catalog[&state_id]["attributes"]
                );
                let discovery = project_discovery(model, &attrs, &state_id, "$f1").unwrap();
                assert_eq!(
                    discovery["supportedStates"].as_array().unwrap().len(),
                    air_sensor_fields(model, &state_id).len()
                );
            }
            apply_observed_payload(
                model,
                &mut attrs,
                "state.airComposition",
                &object_map(json!({"pm25":null})).unwrap(),
            )
            .unwrap();
            let state = project_state(model, &attrs, "state.airComposition").unwrap();
            assert!(state["pm25"].is_null());
            assert_eq!(state["pm25State"], "low");
            assert!(!state.contains_key("qualityState"));
            assert_eq!(
                project_state(model, &attrs, "state.airQuality").unwrap()["qualityState"],
                "good"
            );
            apply_observed_payload(
                model,
                &mut attrs,
                "state.airQuality",
                &object_map(json!({"qualityState":"poor","index":null})).unwrap(),
            )
            .unwrap();
            let quality = project_state(model, &attrs, "state.airQuality").unwrap();
            assert_eq!(quality["qualityState"], "poor");
            assert!(quality["index"].is_null());
            assert!(!quality.contains_key("co2"));
            assert!(!exposes_capability(model, "state.air"));
            assert!(!exposes_capability(model, "data.airAttributes"));
        }
    }
    #[test]
    fn playground_detectors_preserve_independent_alarms_measurements_and_combined_controls() {
        let model = SMOKE_CO_ALARM_V1;
        let mut attrs = default_attributes(model).unwrap();
        assert!(!exposes_capability(model, "state.air"));
        assert!(!exposes_capability(model, "state.smoke"));
        let catalog = project_capability_data(model, &attrs).unwrap();
        assert_eq!(
            catalog["data.carbonMonoxideDetectorAttributes"]["states"],
            catalog["state.carbonMonoxideDetector"]["attributes"]
        );
        apply_observed_payload(model,&mut attrs,"state.carbonMonoxideDetector",&object_map(json!({"concentration":0.5,"concentrationState":"critical","alarmState":"detected"})).unwrap()).unwrap();
        assert_eq!(
            project_state(model, &attrs, "state.carbonMonoxideDetector").unwrap()["concentration"],
            0.5
        );
        assert_eq!(
            project_state(model, &attrs, "state.smokeDetector").unwrap()["alarmState"],
            "clear"
        );
        let result =
            handle_command(model, &mut attrs, "command.testSmokeDetector", &Map::new()).unwrap();
        assert_eq!(result.events.len(), 4);
        assert_eq!(result.events[0].payload["testState"], "testing");
        assert_eq!(
            project_state(model, &attrs, "state.carbonMonoxideDetector").unwrap()["alarmState"],
            "detected"
        );
        assert_eq!(
            project_state(model, &attrs, "state.smokeDetector").unwrap()["testResult"],
            "passed"
        );
        handle_command(
            model,
            &mut attrs,
            "command.setCarbonMonoxideDetectorMute",
            &object_map(json!({"muteState":"muted"})).unwrap(),
        )
        .unwrap();
        assert_eq!(
            project_state(model, &attrs, "state.smokeDetector").unwrap()["muteState"],
            "muted"
        );
        assert!(handle_command(
            model,
            &mut attrs,
            "command.setSmokeDetectorSensitivity",
            &object_map(json!({"sensitivity":"auto"})).unwrap()
        )
        .is_err());
        handle_command(
            model,
            &mut attrs,
            "command.setSmokeDetectorSensitivity",
            &object_map(json!({"sensitivity":"high"})).unwrap(),
        )
        .unwrap();
        let facts = project_discovery(model, &attrs, "state.smokeDetectorSetting", "$f1").unwrap();
        assert_eq!(
            project_state(model, &attrs, "data.smokeDetectorAttributes").unwrap(),
            facts
        );
        assert!(facts["supportedStates"]
            .as_array()
            .unwrap()
            .contains(&json!("sensitivity")));
        assert_eq!(
            project_state(model, &attrs, "state.smokeDetectorSetting").unwrap()["sensitivity"],
            "high"
        );
        apply_observed_payload(
            model,
            &mut attrs,
            "state.carbonMonoxideDetector",
            &object_map(json!({"alarmState":null})).unwrap(),
        )
        .unwrap();
        let state = project_state(model, &attrs, "state.carbonMonoxideDetector").unwrap();
        assert!(state["alarmState"].is_null());
        assert_eq!(state["concentration"], 0.5);
    }

    #[test]
    fn electrical_discovery_and_counter_reads_preserve_zero_unknowns_and_resets() {
        for model in [LIGHT_RGB_DIMMER_V1, PLUG_ENERGY_V1] {
            let mut attrs = default_attributes(model).unwrap();
            assert_eq!(
                project_discovery(model, &attrs, "state.energy", "$f1").unwrap(),
                object_map(json!({"supportedCounters":["importedEnergy"]})).unwrap()
            );
            assert_eq!(
                project_discovery(model, &attrs, "state.power", "$f1").unwrap(),
                object_map(if model == PLUG_ENERGY_V1 {
                    json!({"supportedMeasurements":["activePower","reactivePower","apparentPower"]})
                } else {
                    json!({"supportedMeasurements":["activePower"]})
                })
                .unwrap()
            );
            for value in [json!(12.5), json!(0), json!(0.25), Value::Null] {
                apply_observed_payload(
                    model,
                    &mut attrs,
                    "state.energy",
                    &object_map(json!({"importedEnergy":value})).unwrap(),
                )
                .unwrap();
                let state = project_state(model, &attrs, "state.energy").unwrap();
                assert_eq!(state.len(), 1);
                assert_eq!(state["importedEnergy"].as_f64(), value.as_f64());
                assert_eq!(state["importedEnergy"].is_null(), value.is_null());
            }
            assert!(apply_observed_payload(
                model,
                &mut attrs,
                "state.energy",
                &object_map(json!({"energy":1})).unwrap()
            )
            .is_err());
            attrs.insert("importedEnergy".into(), json!(-1));
            assert!(project_state(model, &attrs, "state.energy").is_err());
        }
    }
}

#[cfg(test)]
mod cover_contract_migration_tests {
    use super::*;
    #[test]
    fn unsupported_latch_does_not_move_or_mutate_a_simulated_cover() {
        for latch in [false, true] {
            let mut attrs = Map::new();
            let original = attrs.clone();
            assert!(control_cover(
                &mut attrs,
                &object_map(json!({"command":"open","latch":latch})).unwrap()
            )
            .is_err());
            assert_eq!(attrs, original);
        }
    }
}

#[cfg(test)]
mod battery_contract_tests {
    use super::*;
    #[test]
    fn models_expose_independent_readings_and_discovery_even_when_unknown() {
        for (model, fields) in [
            (CONTACT_SENSOR_V1, vec!["levelState"]),
            (PRESENCE_SENSOR_V1, vec!["chargingState"]),
            (BUTTON_SCENE_V1, vec!["level"]),
            (LOCK_DEADBOLT_V1, vec!["level", "chargingState"]),
        ] {
            assert!(exposes_capability(model, "data.batteryAttributes"));
            let mut attrs = default_attributes(model).unwrap();
            let facts = project_state(model, &attrs, "data.batteryAttributes").unwrap();
            assert_eq!(facts["supportedStates"], json!(fields));
            for field in &fields {
                attrs.insert(battery_attribute(field).into(), Value::Null);
            }
            let unknown = project_state(model, &attrs, "state.battery").unwrap();
            assert_eq!(unknown.len(), fields.len());
            assert!(unknown.values().all(Value::is_null));
            assert_eq!(
                project_discovery(model, &attrs, "state.battery", "$f1").unwrap(),
                facts
            );
        }
    }
    #[test]
    fn partial_updates_are_atomic_and_preserve_decimals_zero_and_null() {
        let model = LOCK_DEADBOLT_V1;
        let mut attrs = default_attributes(model).unwrap();
        for value in [json!(83.5), json!(0), Value::Null] {
            apply_observed_payload(
                model,
                &mut attrs,
                "state.battery",
                &object_map(json!({"level":value})).unwrap(),
            )
            .unwrap();
            let state = project_state(model, &attrs, "state.battery").unwrap();
            assert_eq!(state["level"], value);
            assert_eq!(state["chargingState"], "notCharging");
        }
        for bad in [
            json!({"level":101}),
            json!({"level":50,"chargingState":"unknown"}),
            json!({"levelState":"low"}),
        ] {
            let before = attrs.clone();
            assert!(apply_observed_payload(
                model,
                &mut attrs,
                "state.battery",
                bad.as_object().unwrap()
            )
            .is_err());
            assert_eq!(attrs, before);
        }
    }
}

/// Project a parameterized Playground read with its original business request.
pub fn project_state_request(
    model_id: &str,
    attrs: &Map<String, Value>,
    capability: &str,
    request: &Map<String, Value>,
) -> Result<Map<String, Value>> {
    if model_id == CAMERA_V1 && video_zones::parameterized(capability) {
        video_zones::read(attrs, capability, request)
    } else if alarm_models::parameterized_data(capability) {
        let command = request
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("Missing alarm command selection"))?;
        alarm_models::discovery(model_id, attrs, capability, command)
            .ok_or_else(|| anyhow!("This model has no alarm command attributes"))?
    } else if energy_models::supported(model_id) {
        energy_models::read(model_id, attrs, capability, request)
    } else if robot_models::supported(model_id) {
        robot_models::read(attrs, capability, request)
    } else {
        project_state(model_id, attrs, capability)
    }
}
pub fn project_discovery_request(
    model_id: &str,
    attrs: &Map<String, Value>,
    capability: &str,
    request: &Map<String, Value>,
    alias: &str,
) -> Result<Map<String, Value>> {
    if energy_models::supported(model_id) {
        energy_models::discovery(model_id, attrs, capability, request)
    } else if robot_models::supported(model_id) {
        robot_models::discovery(attrs, capability, request)
    } else {
        project_discovery(model_id, attrs, capability, alias)
    }
}

// Keep the public clock in seconds, but do timer arithmetic in integer
// seconds and nanoseconds so fractional ticks can reach an exact deadline.
fn simulation_duration(seconds: f64) -> Result<std::time::Duration> {
    std::time::Duration::try_from_secs_f64(seconds).map_err(|_| anyhow!("Invalid simulation time"))
}

/// Advance a Playground fixture clock without changing wall-clock time.
pub fn advance_simulated_time(
    model: &str,
    attrs: &mut Map<String, Value>,
    seconds: f64,
) -> Result<CommandOutcome> {
    if model == MOTION_SENSOR_V1 {
        return settings::advance_motion(attrs, seconds);
    }
    ensure!(
        model == ENERGY_MANAGER_V1,
        "This fixture has no simulation clock"
    );
    energy_models::advance(attrs, seconds)
}

#[cfg(test)]
mod management_tests;

#[cfg(test)]
mod regression_tests;
