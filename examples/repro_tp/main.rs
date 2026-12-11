// 复现：无 effect 祖先 + 带 hsi 子节点，观察 is_render_to_parent 是否被赋值
#[path = "../framework.rs"]
mod framework;

use framework::{Param, Example};
use pi_flex_layout::style::{Dimension, PositionType};
use pi_null::Null;
use pi_style::{
    style::{Aabb2, Hsi, Point2},
    style_type::{
        BackgroundColorType, HeightType, HsiType, MarginLeftType, MarginTopType, OverflowType,
        PositionLeftType, PositionTopType, PositionTypeType, VisibilityType, WidthType,
    },
};
use pi_ui_render::{
    components::{
        calc::EntityKey,
        user::{CgColor, ClearColor, Color, Viewport},
    },
    resource::{NodeCmd, UserCommands},
};
use pi_ui_render::resource::fragment::NodeTag;

fn main() { framework::start(ReproTp::default()) }

#[derive(Default)]
pub struct ReproTp { cmd: UserCommands, hsi: Option<pi_world::prelude::Entity>, frame: u32 }

impl Example for ReproTp {
    fn init(&mut self, mut world: Param, size: (usize, usize)) {
        // 根：无 AsImage / 无 effect
        let root = world.spawn(NodeTag::Div);
        world.user_cmd.push_cmd(NodeCmd(ClearColor(CgColor::new(0.0, 0.0, 0.0, 1.0), true), root));
        world.user_cmd.set_view_port(
            root,
            Viewport(Aabb2::new(Point2::new(0.0, 0.0), Point2::new(size.0 as f32, size.1 as f32))),
        );
        world.user_cmd.set_style(root, WidthType(Dimension::Points(size.0 as f32)));
        world.user_cmd.set_style(root, HeightType(Dimension::Points(size.1 as f32)));
        world.user_cmd.set_style(root, PositionTypeType(PositionType::Absolute));
        world.user_cmd.set_style(root, PositionLeftType(Dimension::Points(0.0)));
        world.user_cmd.set_style(root, PositionTopType(Dimension::Points(0.0)));
        world.user_cmd.set_style(root, MarginLeftType(Dimension::Points(0.0)));
        world.user_cmd.set_style(root, MarginTopType(Dimension::Points(0.0)));
        world.user_cmd.append(root, EntityKey::null().0);

        // 容器：无 effect
        let container = world.spawn(NodeTag::Div);
        world.user_cmd.set_style(container, WidthType(Dimension::Points(400.0)));
        world.user_cmd.set_style(container, HeightType(Dimension::Points(400.0)));
        world.user_cmd.set_style(container, BackgroundColorType(Color::RGBA(CgColor::new(0.1, 0.1, 0.1, 1.0))));
        world.user_cmd.set_style(container, OverflowType(true));
        world.user_cmd.append(container, root);

        // 带 hsi 的子 div（effect），祖先无 effect
        let hsi_div = world.spawn(NodeTag::Div);
        world.user_cmd.set_style(hsi_div, WidthType(Dimension::Points(100.0)));
        world.user_cmd.set_style(hsi_div, HeightType(Dimension::Points(100.0)));
        world.user_cmd.set_style(hsi_div, BackgroundColorType(Color::RGBA(CgColor::new(1.0, 0.0, 0.0, 1.0))));
        world.user_cmd.set_style(
            hsi_div,
            HsiType(Hsi { hue_rotate: 0.0, saturate: -1.0, bright_ness: 0.0 }),
        );
        self.hsi = Some(hsi_div);
        world.user_cmd.append(hsi_div, container);
    }

    fn render(&mut self, cmd: &mut UserCommands) {
        self.frame += 1;
        if self.frame == 30 {
            if let Some(e) = self.hsi { cmd.set_style(e, VisibilityType(false)); }
        }
        if self.frame == 60 {
            if let Some(e) = self.hsi { cmd.set_style(e, VisibilityType(true)); }
        }
    }
}
