    use super::*;

    #[test]
    fn control_state_survives_hits_clear_and_verifies_release_identity() {
        let mut ui = QsInteraction::default();
        let wifi_main = QsControlId::TileMain(QuickTileKind::Wifi);
        let wifi_chev = QsControlId::TileChevron(QuickTileKind::Wifi);
        let vol_sl = QsControlId::MasterVolSlider;

        ui.hits.push(HitItem {
            id: wifi_main.clone(),
            rect: HitRect::new(10.0, 10.0, 60.0, 40.0),
            action: Some(QsAction::ToggleWifiRadio),
            is_slider: false,
        });
        ui.hits.push(HitItem {
            id: wifi_chev.clone(),
            rect: HitRect::new(70.0, 10.0, 30.0, 40.0),
            action: Some(QsAction::OpenPage(QsPage::Wifi)),
            is_slider: false,
        });
        ui.hits.push(HitItem {
            id: vol_sl.clone(),
            rect: HitRect::new(10.0, 70.0, 150.0, 28.0),
            action: Some(QsAction::SetMasterVol),
            is_slider: true,
        });

        ui.last_cursor = Some((25.0, 25.0));
        assert!(ui.recompute_hover());
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Hover);
        assert_eq!(ui.ctrl_state(&wifi_chev), ControlVisualState::Rest);

        // Simulate start of render() clearing hits before drawing controls
        ui.hits.clear();
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Hover);

        // Press and drag slider
        ui.dragging_slider_id = Some(vol_sl.clone());
        ui.pressed_id = Some(vol_sl.clone());
        assert_eq!(ui.ctrl_state(&vol_sl), ControlVisualState::Dragging);

        // Leave resets hover when not dragging, cancel resets all
        ui.dragging_slider_id = None;
        ui.pressed_id = Some(wifi_main.clone());
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Pressed);
        ui.clear_pointer();
        assert_eq!(ui.ctrl_state(&wifi_main), ControlVisualState::Rest);
    }

    #[test]
    fn quick_settings_grid_drag_drop_index_and_slots_work() {
        // 3 columns, grid_x = 16, grid_y = 100, tile_w = 102, col_gap = 10, row_h = 82, count = 5
        assert_eq!(compute_qs_grid_drop_index(5.0, 50.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 0);
        assert_eq!(compute_qs_grid_drop_index(140.0, 120.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 1);
        assert_eq!(compute_qs_grid_drop_index(260.0, 120.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 2);
        assert_eq!(compute_qs_grid_drop_index(40.0, 200.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 3);
        // Clamps bottom-right empty 6th slot to count - 1 (= 4)
        assert_eq!(compute_qs_grid_drop_index(300.0, 260.0, 16.0, 100.0, 102.0, 10.0, 82.0, 5), 4);
        assert_eq!(qs_reorder_visual_slot(2, 1, 3), 1);
        assert_eq!(qs_reorder_visual_slot(3, 1, 3), 2);
        assert_eq!(qs_reorder_visual_slot(2, 4, 1), 3);
    }
