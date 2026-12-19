use crate::cmd::has_paintable_or_ink_erase;
use crate::commands::CommandSpec;

/// Strokes and closed freehand regions.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "paint.stroke",
            "Brush Stroke",
            [],
            None,
            r##"{"drawingRuler":bool=true,"points":[[x,y,pressure?,tiltX?,tiltY?,rotation?,timeMs?,wheel?],…],"brush":{…BrushSettings}?,"preset":name?,"size":0.5..5000 px?,"hardness":0..1?,"opacity":0..1?,"flow":0..1?,"fill":bool=false (fill the region the closed `points` enclose with the brush colour, its edge anti-aliased and softened by hardness, instead of stamping the outline; a closed gesture paints a filled dab, not a ring),"spacing":0..10?,"color":"#rrggbb"|"transparent"?=active drawing color (transparent erases, incompatible with fill),"mode":"normal|multiply|screen|…|clear (erases with this brush)"="normal","erase":bool?,"smoothing":0..1|false? (false: off),"zoom":number=1,"seed":u64?,"target":"pixels"|"mask"|"filterMask"|"quickMask"|{"channel":i}=Channels panel target}"##,
            has_paintable_or_ink_erase,
            crate::brush_cmds::paint_stroke
        ),
        cmd!(
            "paint.freehandFill",
            "Freehand Fill",
            [],
            None,
            r##"{"points":[[x,y],…],"antiAlias":bool=true,"opacity":0..1=1,"layer":id|name?=active,"target":"pixels"|"mask"|"filterMask"|"quickMask"|{"channel":i}|{"color":i}|{"colors":[i,…]}?} (closes the outline and fills with the active paint color, or erases in transparent mode)"##,
            crate::cmd::has_paintable,
            crate::brush_cmds::freehand::run
        ),
    ]
}
