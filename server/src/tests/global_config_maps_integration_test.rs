#[cfg(test)]
#[cfg(feature = "integration_tests")]
mod tests {
    use crate::GlobalConfigService;
    use crate::server::model::map::Map;
    use crate::tests::common;
    use crate::tests::common::REAL_MAP;
    use crate::tests::common::integration_test::before_all;

    #[tokio::test]
    async fn integration_map_set_keeps_unit_fixtures() {
        // Given
        before_all().await;
        // When
        let service = GlobalConfigService::instance();
        // Then
        assert!(service.try_get_map("prt_fixture").is_some(), "unit fixture map missing");
        assert!(service.try_get_map("prt_fild09").is_some(), "full map set missing");
        assert!(
            service.try_get_map(REAL_MAP).unwrap().mob_spawns().is_empty(),
            "fixture {REAL_MAP} must win over the loaded map"
        );
    }

    #[tokio::test]
    async fn map_refs_survive_integration_before_all() {
        // Given
        common::before_all();
        let before = GlobalConfigService::instance().try_get_map(REAL_MAP).unwrap() as *const Map;
        // When
        before_all().await;
        // Then
        let after = GlobalConfigService::instance().try_get_map(REAL_MAP).unwrap() as *const Map;
        assert!(
            std::ptr::eq(before, after),
            "map set was replaced after readers took &'static Map"
        );
    }

    #[test]
    fn common_before_all_loads_full_map_set() {
        // Given
        common::before_all();
        // When
        let loaded = GlobalConfigService::instance().try_get_map("prt_fild09").is_some();
        // Then
        assert!(loaded, "full map set must be loaded before the first reader");
    }
}
