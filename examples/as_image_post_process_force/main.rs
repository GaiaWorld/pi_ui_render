// 复现：后处理节点 + AsImage::Force 缓存命中时，CustomCopyNode 取不到 effect 输出，
// 实例被 set_invaild(true) (ty bit11=2120)，节点消失。
//
// 运行：cargo +nightly-2025-03-04-x86_64-pc-windows-msvc run --example as_image_post_process_force
//       （在 D:\0_rust\pi_ui_render 下）
//
// 前 5 秒：div1 的 AsImage=None，缓存不命中；pass2d 的 FboInfo.post_draw=Some；
//          CustomPostNode 输出=输入；copy 正常；方块可见（灰色，Hsi saturate=-1）。
// 5 秒后：div1 的 AsImage=Force，缓存命中；pass2d 的 FboInfo.post_draw=None；
//          CustomPostNode 输出 None -> CustomCopyNode 的 from[0].target=None
//          -> compare_target 里 set_invaild(true) -> copy_render_obj.ty=2120 -> 方块消失。
//
// 说明：当前 pi_ui_render 的 Node 是 ECS 实体风格（ResetParam/BuildParam/RunParam，
// id/from/to 都是 Entity），输出通过实体上的 SimpleInOut 组件传递。这里让后处理节点的
// data_id 与 pass2d 共用同一个实体（div），从而共享它的 SimpleInOut，供 CustomCopyNode 读取。

#[path = "../framework.rs"]
mod framework;

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

// 5s 后模拟 pass2d 缓存命中（post_draw=None）：让 effect 节点输出 None，
// 以复现下游 CustomCopyNode 在 _from[0].target=None 时的错误 set_invaild。
static FORCE_SKIP: AtomicBool = AtomicBool::new(false);

use pi_world::alter::Alter;
use pi_world::prelude::{App, Entity, IntoSystemConfigs, Local, Query, SingleResMut};
use framework::{Example, Param};
use pi_bevy_render_plugin::{PiRenderGraph, RenderContext, SimpleInOut};
use pi_bevy_render_plugin::node::{Node, NodeId as GraphNodeId};
use pi_bevy_render_plugin::render_cross::GraphId;
use pi_flex_layout::style::{Dimension, PositionType};
use pi_futures::BoxFuture;
use pi_null::Null;
use pi_share::ShareRefCell;
use pi_style::{
    style::{Aabb2, Hsi, Point2},
    style_type::{
        AsImageType, BackgroundColorType, HeightType, HsiType, MarginLeftType, MarginTopType,
        PositionLeftType, PositionTopType, PositionTypeType, RotateType, WidthType,
    },
};
use pi_ui_render::components::draw_obj::FboInfo;
use pi_ui_render::components::pass_2d::{Camera, PostProcessInfo, RenderTarget};
use pi_ui_render::components::user::AsImage;
use pi_bevy_ecs_extend::prelude::OrInitSingleRes;
use pi_ui_render::resource::PostProcessCmd;
use pi_ui_render::resource::RenderContextMarkType;
use pi_ui_render::resource::fragment::NodeTag;
use pi_ui_render::system::system_set::UiSystemSet;
use pi_ui_render::{
    components::{
        calc::EntityKey,
        user::{CgColor, ClearColor, Color, Viewport},
    },
    resource::{NodeCmd, UserCommands},
    prelude::UiStage,
};
use wgpu::CommandEncoder;

fn main() { framework::start(CustomPostExample::default()) }

pub struct CustomPostExample {
    div1: Option<Entity>,
    start: Instant,
    forced: bool,
}

impl Default for CustomPostExample {
    fn default() -> Self {
        Self { div1: None, start: Instant::now(), forced: false }
    }
}

impl Example for CustomPostExample {
    fn setting(&mut self, app: &mut App) {
        app.add_system(UiStage, create_post_graph.in_set(UiSystemSet::NextSetting));
        app.add_system(UiStage, debug_cams.in_set(UiSystemSet::IsRun));
    }

    fn init(&mut self, mut world: Param, size: (usize, usize)) {
        // 根节点（对齐 examples/hsi 的可用写法：用 set_view_port 设置视口）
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
        world.user_cmd.set_style(root, AsImageType(pi_style::style::AsImage::Force));
        world.user_cmd.append(root, <EntityKey as Null>::null().0);

        // 带后处理的方块：初始 AsImage=None（不缓存），5 秒后改成 Force
        let div1 = world.spawn(NodeTag::Div);
        world.user_cmd.set_style(div1, PositionTopType(Dimension::Points(80.0)));
        world.user_cmd.set_style(div1, PositionLeftType(Dimension::Points(80.0)));
        world.user_cmd.set_style(div1, WidthType(Dimension::Points(200.0)));
        world.user_cmd.set_style(div1, HeightType(Dimension::Points(200.0)));
        world.user_cmd.set_style(div1, AsImageType(pi_style::style::AsImage::None));
        world.user_cmd.set_style(
            div1,
            BackgroundColorType(Color::RGBA(CgColor::new(1.0, 0.0, 0.0, 1.0))),
        );
        world.user_cmd.set_style(
            div1,
            HsiType(Hsi { hue_rotate: 0.0, saturate: -1.0, bright_ness: 0.0 }),
        );
        world.user_cmd.append(div1, root);

        // 给 div1 一个子节点，提供稳定内容（对齐 hsi 例子）
        let child = world.spawn(NodeTag::Div);
        world.user_cmd.set_style(child, PositionTopType(Dimension::Points(40.0)));
        world.user_cmd.set_style(child, WidthType(Dimension::Points(120.0)));
        world.user_cmd.set_style(child, HeightType(Dimension::Points(120.0)));
        world.user_cmd.set_style(
            child,
            BackgroundColorType(Color::RGBA(CgColor::new(0.0, 1.0, 0.0, 1.0))),
        );
        world.user_cmd.append(child, div1);

        // 后处理效果实体（作为 AsImage.post_process），由 create_post_graph 建图节点
        let post_entity = world.spawn(NodeTag::Div);
        world.user_cmd.push_cmd(PostProcessCmd(post_entity, div1));

        self.div1 = Some(div1);
        self.start = Instant::now();
    }

    fn render(&mut self, cmd: &mut UserCommands) {
        if !self.forced && self.start.elapsed() >= Duration::from_secs(5) {
            if let Some(div1) = self.div1 {
                cmd.set_style(div1, AsImageType(pi_style::style::AsImage::Force));
                FORCE_SKIP.store(true, Ordering::Relaxed);
                println!("[repro] 5s: 模拟缓存命中 (effect 输出 None) -> 期望 copy set_invaild(true)，div1 消失 (ty=2120)");
            }
            self.forced = true;
        }
    }
}

/// effect 节点（模拟 app 的自定义后处理节点）：
/// - 缓存未命中：pass2d 的 post_draw=Some，输出 = 输入（pass2d 的 out），copy 有效
/// - 缓存命中：pass2d 的 post_draw=None（后处理被跳过），输出 None，
///   下游 CustomCopyNode 的 from[0].target=None -> set_invaild(true)
///
/// data_id 与 pass2d 共用同一实体，所以 id == from[0]，读写同一份 SimpleInOut。
pub struct CustomPostNode {
    last_skipped: Option<bool>,
    frame: u32,
}

impl Node for CustomPostNode {
    type ResetParam = Query<'static, &'static mut SimpleInOut>;
    type BuildParam = (
        Query<'static, &'static FboInfo>,
        Query<'static, &'static mut SimpleInOut>,
        Query<'static, &'static RenderTarget>,
        Query<'static, &'static PostProcessInfo>,
        Query<'static, &'static Camera>,
        OrInitSingleRes<'static, RenderContextMarkType<AsImage>>,
        Query<'static, &'static AsImage>,
    );
    type RunParam = ();

    fn reset<'a>(
        &'a mut self,
        param: &'a mut Self::ResetParam,
        _context: RenderContext,
        id: Entity,
    ) {
        if let Ok(mut r) = param.get_mut(id) {
            r.target = None;
        }
    }

    fn build<'a>(
        &'a mut self,
        param: &'a mut Self::BuildParam,
        _context: RenderContext,
        id: Entity,
        from: &'a [Entity],
        _to: &'a [Entity],
    ) -> Result<(), String> {
        let from_id = match from.first() {
            Some(f) => *f,
            None => return Ok(()),
        };
        let skipped = FORCE_SKIP.load(Ordering::Relaxed)
            || param.0.get(from_id).map(|f| f.post_draw.is_none()).unwrap_or(false);
        let input_target = match param.1.get(from_id) {
            Ok(io) => io.target.clone(),
            Err(_) => None,
        };
        let input_rect = match param.1.get(from_id) {
            Ok(io) => io.valid_rect,
            Err(_) => None,
        };
        let rt_some = param.2.get(from_id).map(|rt| rt.target.is_some()).unwrap_or(false);
        let has_effect = param.3.get(from_id).map(|pp| pp.has_effect()).unwrap_or(false);
        let not_only = param.3.get(from_id).map(|pp| pp.is_not_only_as_image(&param.5)).unwrap_or(false);
        let mark_dbg = param.3.get(from_id).map(|pp| format!("{:?}", pp.effect_mark)).unwrap_or_else(|_| "mark=Err".to_string());
        let asimg = param.6.get(from_id).map(|a| format!("{:?}", a.level)).unwrap_or_else(|_| "AsImage=Err".to_string());
        let fbo_some = param.0.get(from_id).map(|f| f.fbo.is_some()).unwrap_or(false);
        let cam_info = match param.4.get(from_id) {
            Ok(c) => format!(
                "own={} visible={} to_parent={} vp=({},{})-({},{})",
                c.is_render_own, c.is_visible, c.is_render_to_parent,
                c.view_port.mins.x, c.view_port.mins.y, c.view_port.maxs.x, c.view_port.maxs.y
            ),
            Err(_) => "cam=Err".to_string(),
        };
        let bbox = param.2.get(from_id).map(|rt| {
            format!("bb=({},{})-({},{})", rt.bound_box.mins.x, rt.bound_box.mins.y, rt.bound_box.maxs.x, rt.bound_box.maxs.y)
        }).unwrap_or_else(|_| "bb=Err".to_string());
        self.frame = self.frame.wrapping_add(1);
        let has_input = input_target.is_some();
        let transition = self.last_skipped != Some(skipped);
        if transition || self.frame % 30 == 1 {
            println!(
                "[repro][state] f={} skip={} asimg={} has_effect={} not_only={} fbo_some={} rt.target_some={} in_target_some={} {} {} pass2d={:?} mark={}",
                self.frame, skipped, asimg, has_effect, not_only, fbo_some, rt_some, has_input, cam_info, bbox, from_id, mark_dbg
            );
        }
        if transition {
            self.last_skipped = Some(skipped);
        }
        if let Ok(mut out) = param.1.get_mut(id) {
            if skipped {
                out.target = None;
                out.valid_rect = None;
            } else {
                out.target = input_target;
                out.valid_rect = input_rect;
            }
            if transition {
                println!(
                    "[repro][effect] skip={} has_input_target={} -> out.target_some={} pass2d={:?}",
                    skipped, has_input, out.target.is_some(), from_id
                );
            }
        }
        Ok(())
    }

    fn run<'a>(
        &'a mut self,
        _param: &'a Self::RunParam,
        _context: RenderContext,
        _commands: ShareRefCell<CommandEncoder>,
        _id: Entity,
        _from: &'a [Entity],
        _to: &'a [Entity],
    ) -> BoxFuture<'a, Result<(), String>> {
        Box::pin(async move { Ok(()) })
    }
}

/// 全局诊断：每秒打印所有 Camera 的 is_render_own / is_visible，判断管线是否真的激活了 pass
pub fn debug_cams(q: Query<(Entity, &Camera)>, mut frame: Local<u32>) {
    *frame = (*frame).wrapping_add(1);
    if *frame % 120 != 1 {
        return;
    }
    let mut total = 0u32;
    let mut own = 0u32;
    let mut vis = 0u32;
    let mut detail = String::new();
    for (e, c) in q.iter() {
        total += 1;
        if c.is_render_own { own += 1; }
        if c.is_visible { vis += 1; }
        detail.push_str(&format!(
            "[{:?} own={} vis={} vp={}x{}] ",
            e, c.is_render_own, c.is_visible,
            c.view_port.maxs.x - c.view_port.mins.x,
            c.view_port.maxs.y - c.view_port.mins.y
        ));
    }
    println!("[repro][cams] f={} total={} own={} vis={} {}", *frame, total, own, vis, detail);
}

// 为每个 AsImage 创建后处理节点，并把 post_process 实体的 GraphId 设成该节点
pub fn create_post_graph(
    query: Query<(Entity, &AsImage)>,
    mut query1: Alter<Option<&GraphId>, (), GraphId, ()>,
    mut io_alter: Alter<(), (), SimpleInOut, ()>,
    mut rg: SingleResMut<PiRenderGraph>,
    mut post_io_ready: Local<Vec<Entity>>,
) {
    for (pass2d, as_image) in query.iter() {
        let post = as_image.post_process;
        if post.is_null() {
            continue;
        }
        // 已有图节点则跳过
        match query1.get(post) {
            Ok(r) => {
                if r.is_some() {
                    continue;
                }
            }
            Err(_) => (),
        };
        // 阶段一：先只插入 SimpleInOut。pi_world 的 Alter 在同一 system 运行内
        // 不支持多次变更：插入组件会改变实体 archetype，若紧接着再 alter 写 GraphId，
        // 第二次写入会基于旧映射而丢失。故本帧只插入、不写 GraphId。
        if !post_io_ready.contains(&post) {
            if io_alter.alter(post, SimpleInOut::default()).is_ok() {
                post_io_ready.push(post);
            }
            return;
        }
        // 阶段二：SimpleInOut 已就绪，创建后处理节点并写 GraphId（同样本帧只做一次变更）
        let graph_node_id = match rg.add_node(
            format!("Test_CustomPost{:?}", post),
            CustomPostNode { last_skipped: None, frame: 0 },
            GraphNodeId::default(),
            post,
        ) {
            Ok(r) => r,
            Err(e) => {
                log::error!("node: {:?}, {:?}", format!("Test_CustomPost_{:?}", post), e);
                return;
            }
        };
        let _ = query1.alter(post, GraphId(graph_node_id));
        println!(
            "[repro] create_post_graph pass2d={:?} post={:?} graph={:?}",
            pass2d, post, graph_node_id
        );
        return;
    }
}
