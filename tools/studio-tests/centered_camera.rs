    #[test]
    fn gk_auto_follow_centers_the_pointer_and_clamps_at_edges() {
        let make = |target: (f32, f32)| CursorTrack::new(
            (0..=240).map(|i| {
                let t = i as f32 / 30.0;
                let (x, y) = if t < 1.0 { (0.5, 0.5) } else { target };
                (t, x, y)
            }).collect(), vec![], vec![],
        );
        for scale in [1.5f32, 2.0, 4.0] {
            let half = 0.5 / scale;
            for target in [(0.6f32, 0.4f32), (0.0, 0.0), (1.0, 1.0), (0.02, 0.98)] {
                let track = make(target);
                let expected = (target.0.clamp(half, 1.0-half), target.1.clamp(half, 1.0-half));
                let at = |t| track.follow_in_view(0.0, t, 9.0, scale, WHOLE_FRAME).unwrap();
                let focus = at(8.0);
                assert!((focus.0-expected.0).abs()<1e-4 && (focus.1-expected.1).abs()<1e-4,
                    "scale {scale} target {target:?}, focus {focus:?}");
                // The resulting viewport never reveals pixels outside the source.
                assert!(focus.0-half >= -1e-6 && focus.0+half <= 1.0+1e-6);
                assert!(focus.1-half >= -1e-6 && focus.1+half <= 1.0+1e-6);
                if target == (0.6, 0.4) {
                    let screen_x = (target.0-(focus.0-half))*scale;
                    let screen_y = (target.1-(focus.1-half))*scale;
                    assert!((screen_x-0.5).abs()<1e-3 && (screen_y-0.5).abs()<1e-3);
                    let early = at(1.05);
                    assert!(early.0>0.5 && early.0<focus.0, "keep the camera transition smooth");
                    assert_eq!(at(1.05), early, "seeking does not change camera position");
                }
            }
        }
        let cropped = make((0.65,0.5));
        let focus = cropped.follow_in_view(0.0,8.0,9.0,2.0,[0.4,0.0,0.8,1.0]).unwrap();
        assert!((focus.0-0.625).abs()<1e-4, "center in crop coordinates: {focus:?}");
    }
