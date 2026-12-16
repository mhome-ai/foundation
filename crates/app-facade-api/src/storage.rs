//! App entrypoints reuse the canonical Storage domain and Core session contracts.
pub use core_api::ObjectStorageSession;
pub use storage_api::*;
pub const PREFIX: &str = "/app/object-storage/";

/// Space-member subtree capacity management; independent of content ownership.
pub const SET_FOLDER_LIMIT_TARGET: &str = "/app/object-storage/folders/set-limit";

/// User management results attach the creation identity only to home/ Folders.
/// Native Plugin management and session DTOs keep their original shape.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ManagedFolder {
    #[serde(flatten)]
    pub folder: ObjectStorageFolder,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub incarnation: Option<String>,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ManagedFolderList {
    pub folders: Vec<ManagedFolder>,
}

/// User App request. Only recursive deletion requires the selected creation.
/// The path-only ObjectStorageDeleteFolderRequest belongs to the Node protocol.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ManagedFolderDeleteRequest {
    pub folder_id: String,
    #[serde(default)]
    pub recursive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_incarnation: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn management_reads_round_trip_the_selected_creation_without_changing_node_requests() {
        let home = json!({
            "id": "home/photos", "incarnation": "selected", "system": false, "deleting": false,
            "usedBytes": "1", "reservedBytes": "0", "objectCount": "1",
            "createdAtMs": "1", "updatedAtMs": "1",
            "quota": {"usedBytes": "1", "reservedBytes": "0", "maxBytes": null,
                      "remainingBytes": null, "exceeded": false}
        });
        let mut plugin = home.clone();
        plugin["id"] = json!("plugin/camera/one/recordings");
        plugin.as_object_mut().unwrap().remove("incarnation");
        let wire = json!({"folders": [home, plugin]});
        let list: ManagedFolderList = serde_json::from_value(wire.clone()).unwrap();
        assert_eq!(serde_json::to_value(&list).unwrap(), wire);
        let selected = &list.folders[0];
        let request = ManagedFolderDeleteRequest {
            folder_id: selected.folder.id.clone(),
            recursive: true,
            expected_incarnation: selected.incarnation.clone(),
        };
        let request = serde_json::to_value(request).unwrap();
        assert_eq!(
            request,
            json!({"folderId":"home/photos","recursive":true,"expectedIncarnation":"selected"})
        );
        assert!(serde_json::from_value::<ObjectStorageDeleteFolderRequest>(request).is_err());
        let empty: ManagedFolderDeleteRequest =
            serde_json::from_value(json!({"folderId":"home/photos"})).unwrap();
        assert_eq!(
            serde_json::to_value(empty).unwrap(),
            json!({"folderId":"home/photos","recursive":false})
        );
    }
}
