
use std::{mem::transmute, ops::Range};

use pi_world::{prelude::{Entity, OrDefault, ParamSet, Query, SingleRes, SystemParam}, query::QueryError, single_res::SingleResMut};
use pi_bevy_ecs_extend::prelude::{OrInitSingleResMut, OrInitSingleRes, Layer};
use pi_bevy_render_plugin::{asimage_url::RenderTarget as RenderTarget1};

use pi_assets::asset::Handle;
use pi_bevy_asset::ShareAssetMgr;
use pi_bevy_post_process::PostprocessResource;
use pi_bevy_render_plugin::{
	ScreenWithPostprocess,
    node::Node, PiRenderDevice, PiRenderQueue, PiSafeAtlasAllocator, PiScreenTexture, RenderContext, SimpleInOut
};
use pi_futures::BoxFuture;
use pi_null::Null;
use pi_render::components::view::target_alloc::{GetTargetView, SafeAtlasAllocator, SafeTargetView};
use pi_postprocess::prelude::PostprocessTexture;
use pi_render::{
    components::view::target_alloc::ShareTargetView,
    renderer::texture::texture_view::ETextureViewUsage,
    rhi::{
        asset::RenderRes,
        pipeline::RenderPipeline,
        shader::BindLayout,
        texture::PiRenderDefault,
        CommandEncoder,
    },
};

use pi_share::{ShareRefCell, Share};
use pi_style::style::AsImage as AsImage1;
use wgpu::RenderPass;

use crate::{
    components::{
        calc::{EntityKey, Quad, WorldMatrix}, draw_obj::{DynTargetType, FboInfo, InstanceIndex}, pass_2d::{CacheTarget, Camera, Draw2DList, DrawElement, ParentPassId, PostProcess, PostProcessInfo, RenderTarget, RenderTargetCache, ScreenTarget}, user::{Aabb2, AsImage, RenderTargetType, Viewport}
    }, resource::{
        RenderContextMarkType, draw_obj::{InstanceContext, RenderState, TargetCacheMgr}
    }, shader1::batch_meterial::{CameraBind, UvUniform, UvUniformMut}, system::base::pass::pass_life::set_invaild
};
use crate::components::pass_2d::IsSteady;


/// Pass2D 渲染图节点
// #[derive(Clone)]
pub struct Pass2DNode {
    pub pass2d_id: Entity,
	// pub output_target: Option<ShareTargetView>, // 握住一个ShareTargetView， 该view占用了分配空间， 当它释放时，空间可能被释放
	pub render_target: Option<ShareTargetView>, // 握住一个ShareTargetView， 该view占用了分配空间， 当它释放时，空间可能被释放
}

#[derive(SystemParam)]
pub struct BuildParam<'w> {
	query: ParamSet<'w, (
		
		Query<
			'static,
			(
				&'static Layer,
				&'static mut Camera,
				&'static ParentPassId,
				&'static RenderTarget,
				Option<&'static AsImage>,
				&'static IsSteady,
				&'static mut PostProcess, 
				&'static PostProcessInfo, 
				&'static InstanceIndex,
				&'static Draw2DList,
				&'static mut FboInfo,
				&'static mut RenderTarget1,
				// &'static IsShow, 
				// Entity,
			),
		>,
		
		Query<'static, (&'static InstanceIndex, &'static mut FboInfo, &'static mut RenderTarget1)>,
	)>,
	query_pass_node: Query<
        'w,
        (
            &'static DynTargetType,
            OrDefault<RenderTargetType>,
        ),
    >,
	query_out: Query<'w, &'static mut SimpleInOut>,
	query_render_target: Query<'w, &'static RenderTarget>,
	post_resource: SingleRes<'w, PostprocessResource>,
    pipline_assets: SingleRes<'w, ShareAssetMgr<RenderRes<RenderPipeline>>>,
	atlas_allocator: SingleRes<'w, PiSafeAtlasAllocator>,
	device: SingleRes<'w, PiRenderDevice>,
	queue: SingleRes<'w, PiRenderQueue>,
	surface: SingleRes<'w, PiScreenTexture>,
	cache_target: SingleRes<'w, TargetCacheMgr>,
	as_image_mark_type: OrInitSingleRes<'w, RenderContextMarkType<AsImage>>,
	instance_draw: OrInitSingleResMut<'w, InstanceContext>,	
}

#[derive(SystemParam)]
pub struct RunParam<'w> {
	fbo_query: Query<
		'w,
		(&'static FboInfo,
		&'static RenderTarget1),
	>,
	root_query1: Query<'w, &'static Viewport>,
	quad: Query<'w, &'static Quad>,
	layer_query: Query<'w, &'static Layer>,

    pass2d_query: Query<'w,(&'static Camera, &'static RenderTarget, &'static FboInfo)>,
	post_query: Query<'w, &'static PostProcess>,
    // graph_id_query: Query<'w, &'static GraphId>,
    screen: SingleRes<'w, ScreenTarget>,
    surface: SingleRes<'w, PiScreenTexture>,
	post_target: OrInitSingleRes<'w, ScreenWithPostprocess>,
	instance_draw: OrInitSingleRes<'w, InstanceContext>,
	query_parent: Query<'w, &'static ParentPassId>,
	render_cross_query: Query<'w, &'static pi_bevy_render_plugin::render_cross::DrawList>,
	render_cross_entitys: OrInitSingleRes<'w, pi_bevy_render_plugin::render_cross::CrossRenderDrawListEntities>,
}

impl Pass2DNode {
    pub fn new(pass2d_id: Entity) -> Self {
        Self {
            pass2d_id,
            // last_post_key: EntityKey::default(),
            // rt: None,
			// post_draw: None,
			// output_target: None,
			render_target: None,
            // param,
        }
    }
}

pub struct Exclude<'a> {
	from: &'a[Entity],
	query: &'a Query<'static, &'static mut SimpleInOut>,
	index: usize,
}

impl<'a> Iterator for Exclude<'a> {
	type Item = &'a ShareTargetView;

	fn next(&mut self) -> Option<Self::Item> {
		
		loop {
			if self.index >= self.from.len() {
				return None;
			}
			self.index += 1;
			// self.form.iter
			match self.query.get(self.from[self.index - 1]) {
				Ok(r) => match &r.target {
					Some(r) => return Some(r),
					None => (),
				},
				Err(_) => (),
			}
		}
		
	}
}

pub struct ExcludeTo<'a> {
	to: &'a[Entity],
	query: &'a Query<'static, &'static RenderTarget>,
	index: usize,
}

impl<'a> Iterator for ExcludeTo<'a> {
	type Item = &'a ShareTargetView;

	fn next(&mut self) -> Option<Self::Item> {
		loop {
			if self.index >= self.to.len() {
				return None;
			}
			self.index += 1;
			// self.form.iter
			match self.query.get(self.to[self.index - 1]) {
				Ok(r) => match &r.target {
					Some(r) => return Some(r),
					None => (),
				},
				Err(_) => (),
			}
		}
	}
}

// (, Handle<RenderRes<BindGroup>>)


impl Node for Pass2DNode {

	type BuildParam = BuildParam<'static>;
    type RunParam = RunParam<'static>;

	type ResetParam = Query<'static, &'static mut SimpleInOut>;
	
	fn reset<'a>(
		&'a mut self,
		param: &'a mut Self::ResetParam,
		_context: RenderContext,
		id: Entity,
	) {
		log::debug!("GraphNode(Pass2DNode) reset, id:{:?}", id);
		if let Ok(mut r) = param.get_mut(id) {
			if let Some(t) = &mut r.target {
				*t = Share::new(t.downgrade());
			}
		}
		// 本节点所有后继已经 build 完成，后处理输入的 rt 不再需要占用矩形区域。
		// 这里只降级为非持有视图，底层纹理仍由 fbo_info.fbo 持有，run 阶段还能采样。
		if let Some(t) = &mut self.render_target {
			*t = Share::new(t.downgrade());
		}
	}

	/// 用于给pass2d分配fbo
	fn build<'a>(
		&'a mut self,
		// world: &'a mut pi_world::world::World,
		param: &'a mut Self::BuildParam,
		_context: pi_bevy_render_plugin::RenderContext,
		// input: &'a Self::Input,
		// _usage: &'a pi_bevy_render_plugin::node::ParamUsage,
		id: Entity,
		from: &'a [Entity],
		to: &'a [Entity],
	) -> Result<(), String> {
		let pass2d_id = self.pass2d_id;
		// 上一帧 reset 已把 rt 降为非持有视图，这里彻底放掉，避免跨帧占位
		self.render_target = None;
		let mut out = param.query_out.get_mut(id).unwrap();
		let out = &mut *out;
		let out = unsafe {transmute::<_, &'static mut SimpleInOut>(out)}; // 非安全防止转换生命周期， 使得query_out可再次使用
		out.target = None; // 删除旧的
		// let mut out = SimpleInOut {
		// 	target: None,
		// 	valid_rect: None,
		// };
		log::debug!("build,pass2d_id: {:?}, node: {:?}, from: {:?}, to: {:?}", pass2d_id, id, from, to);
		// let t1 = std::time::Instant::now();
		// let mut param = query_param_state.get_mut(world);
		// pass2d_id为null， 表示一个空节点， 空节点在全局只会有一个， 用于将所有根节点渲染到屏幕
		
		// log::warn!("run1======{:?}", pass2d_id);
		let p0 = param.query.p0();
		let (layer, 
			mut camera,
			parent_pass2d_id,
			render_target, 
			as_image,
			is_steady,
			mut post_process, 
			post_process_info,
			instance_index,
			list0,
			mut fbo_info, mut out_target) = match p0.get_mut(pass2d_id) {
			Ok(r) if r.0.layer() > 0 => r,
			_ => return Ok(()),
		};

		// 非fbo节点， 不build
		if !parent_pass2d_id.0.is_null() && !post_process_info.has_effect() {
			return Ok(());
		}
		
		log::trace!(pass = format!("{:?}", pass2d_id).as_str(); "build graph node, instance_index: {:?}, has_effect: {:?},pass2d_id: {:?}", instance_index, post_process_info.has_effect(), pass2d_id);

		match &**param.surface {
			Some(r) => r,
			_ => return Ok(()),
		};

		let (t_type, last_rt_type) = {
			match param.query_pass_node.get(layer.root()) {
				Ok(r) => (
					r.0.clone(),
					r.1.clone()
				),
				_ => {
					return Ok(())
				}
			}
		}; 

		// SAFE: 保证渲染图并行时不会访问同时访问同一个实体的renderTarget，这里的转换是安全的
		let render_target = unsafe { &mut *(render_target as *const RenderTarget as *mut RenderTarget) };
		// let t3 = std::time::Instant::now();
		// log::warn!("graph build======{:?}, {:?}, {:?}, {:?}", pass2d_id, list.transparent, list.opaque, &render_target.bound_box);
		// log::warn!("run graph4==============, pass2d_id: {:?}, input count: {}, opaque: {}, transparent: {}, is_active: {:?}, is_changed: {:?}, opaque_list: {:?}, transparent_list: {:?}, view_port: {:?}, render_target: {:?}", pass2d_id, input.0.len(), list.opaque.len(), list.transparent.len(), camera.is_active, camera.is_change, &list.opaque, &list.transparent, &camera.view_port, &render_target.target);
		
		// if content_box.layout.width() >= 700.0 && content_box.layout.height() >= 910.0 {
		// 	println!("pass1, {:?}", (pass2d_id, camera.is_active, parent_pass2d_id.is_null(), list0.instance_range.len(),  content_box.layout.width(), content_box.layout.height()));
		// }
		let is_not_only_as_image = post_process_info.is_not_only_as_image(&param.as_image_mark_type);
		log::trace!(pass = format!("{:?}", pass2d_id).as_str();"build graph node1, pass2d_id: {pass2d_id:?}, \nparent_pass2d_id: {:?}, \nis_active: {:?}, \nview_port: {:?}, \nfrom: {from:?}, \nto: {to:?}", parent_pass2d_id, camera.is_render_own, &camera.view_port);

		let mut render_to_fbo = false;
		let (offsetx, offsety) = (
			render_target.bound_box.mins.x - camera.view_port.mins.x,
			render_target.bound_box.mins.y - camera.view_port.mins.y,
		);
		let (view_port_w, view_port_h) = (
			camera.view_port.maxs.x - camera.view_port.mins.x,
			camera.view_port.maxs.y - camera.view_port.mins.y,
		);
		// let (fbo_width, fbo_height) = if parent_pass2d_id.0.is_null() {
		// 	// 根节点， fbo为视口大小
		// 	let view_port = param.query_view_port.get(pass2d_id).unwrap();
		// 	(
		// 		view_port.maxs.x - view_port.mins.x,
		// 		view_port.maxs.y - view_port.mins.y,
		// 	)
		// } else{
		// 	(view_port_w, view_port_h)
		// };
		// let next_target = &mut param.temp_next_target.0;

		// if list.opaque.len() > 0 || list.transparent.len() > 0 {
		let catch_target = match &render_target.target {
			Some(r) => Some(r.clone()),
			// StrongTarget::Raw(r) => Some(r.0.clone()),
			_ => None,
		};

		let mut r_target = None;

		log::debug!("build1, pass2d_id: {:?}, has_catch: {:?}, parent_pass2d_id: {:?}, is_render_own: {:?}, has_effect: {:?}, is_not_only_as_image: {:?}", 
			pass2d_id, 
			catch_target.is_some(), 
			parent_pass2d_id, 
			camera.is_render_own, 
			post_process_info.has_effect(),
			is_not_only_as_image,
		);
		if let Some(catch_target) = catch_target {
			out.target = Some(catch_target.clone()); // 缓存fbo
			if is_not_only_as_image {
				// 如果存在后处理， 并且有缓存， 那么不需要重新渲染（缓存的是后处理结果）
				fbo_info.post_draw = None; // 不进行后处理， 因为渲染上下文未改变， 并且渲染结果已经缓存
				out.valid_rect = Some((offsetx as u32, offsety as u32, view_port_w as u32, view_port_h as u32));
			} else {
				// 不存在后处理时， 缓存的是后处理前的结果 
				r_target = Some(catch_target);  
			}
		} else if camera.is_render_own || parent_pass2d_id.0.is_null() {
			if parent_pass2d_id.0.is_null() && RenderTargetType::Screen == last_rt_type {
				// 需要渲染到屏幕的根节点， 不需要分配fbo
				return Ok(())
			} else if let Some(input_fbo) = is_only_one_pass(from, &mut param.query_out, &param.instance_draw, &list0.instance_range, (render_target.bound_box.maxs.x - render_target.bound_box.mins.x) as u32, (render_target.bound_box.maxs.y - render_target.bound_box.mins.y) as u32) {
				log::debug!("is_only_one_pass================={:?}", pass2d_id);
				// 如果只有一个输入，并且draw2dList中也只存在一个渲染对象(该渲染对象一定是将输入fb拷贝到目标上)
				// 此时， 可直接将输入作为输出
				r_target = input_fbo.target.clone();
				camera.is_render_own = false; // 自身不渲染（渲染结果跟输入完全一样， 直接使用了输入fbo的结果）
				render_to_fbo = true;
			} else {
				// log::warn!("get_or_create================={:?}", (pass2d_id, _id, _from, ));
				// 否则渲染到临时fbo上

				let exclude = Exclude {
					from,
					query: &param.query_out,
					index: 0
				};
				let mut exclude_to = ExcludeTo {
					to,
					query: &param.query_render_target,
					index: 0,
				};
				if is_not_only_as_image {
					// 存在后处理， 不需要排除后继节点的缓存
					exclude_to.index = to.len();
				};
				match render_target.get_or_create(
					&param.atlas_allocator,
					as_image,
					&param.cache_target,
					&param.as_image_mark_type,
					post_process_info,
					&t_type,
					16 * 1024 * 1024, // 默认最多缓存16M的target，可配置？TODO
					exclude.chain(exclude_to),
					!is_not_only_as_image,
					is_steady.0,
				) {
					
					Some(r) => {
						
						// for i in input.0.values() {
						// 	if let Some(t) = &i.target {
						// 		log::debug!("alloc input =============={:?}", (pass2d_id, r.index, &t.target().colors[0].1));
						// 	} else {
						// 		log::debug!("alloc input =============={:?}", (pass2d_id, false));
						// 	}
							
						// }
						// next_target.clear();
						render_to_fbo = true;
						log::debug!("alloc rendertarget========{:?}", (self.pass2d_id, id, from, r.target().colors[0].0.id, r.rect()));
						// log::debug!("build========{:?}", (pass2d_id, &r.target().colors[0].0));
						r_target = Some(r.clone());
						

						RenderPassTarget::Fbo(r)
					}
					None => {
						// next_target.clear();
						#[cfg(debug_assertions)]
						{
							log::debug!("none==============={:?}", pass2d_id);
						}
						// 不进行渲染（可能由父节点对它进行渲染, 也可能渲染目标尺寸为0）
						return Ok(());
					}
				};

				
			};
			// let t4 = std::time::Instant::now();

			out.valid_rect = Some((offsetx as u32, offsety as u32, view_port_w as u32, view_port_h as u32));
			if let (Some(rt), true) = (&mut r_target, render_to_fbo) {
				if is_not_only_as_image {
					let mut target = PostprocessTexture::from_share_target(rt.clone(), wgpu::TextureFormat::pi_render_default());
					let rect: guillotiere::euclid::Box2D<i32, guillotiere::euclid::UnknownUnit> = rt.rect().clone();

					let dst_size = if parent_pass2d_id.0.is_null() {
						// 根节点必须整个target做后处理
						target.use_x = rect.min.x as u32; // TODO(浮点误差？)
						target.use_y = rect.min.y as u32;
						(rect.max.x as u32 - rect.min.x as u32, rect.max.y as u32 - rect.min.y as u32)
					} else {
						// 其他节点只对脏区域做后处理
						target.use_x = rect.min.x as u32 + offsetx as u32; // TODO(浮点误差？)
						target.use_y = rect.min.y as u32 + offsety as u32;
						(view_port_w as u32, view_port_h as u32)
					};

					// log::warn!("dst_size============{:?}, {:?}", dst_size, &post_info.effect_mark);

					target.use_w = dst_size.0;
					target.use_h = dst_size.1;
					
					
					// 渲染后处理
					if let Ok(post_draw) = post_process.calc(
						16, 
						&param.device, 
						&param.queue, 
						// target,
						PostprocessTexture::from_share_target(rt.clone(), wgpu::TextureFormat::pi_render_default()),
						dst_size,
						&param.atlas_allocator,
						&param.post_resource.resources,
						&param.pipline_assets,
						t_type.no_depth,
						wgpu::TextureFormat::pi_render_default(),
					) {
						if let ETextureViewUsage::SRT(post_target) = post_draw.1.view {
							let target_size = ((rect.max.x - rect.min.x) as u32, (rect.max.y - rect.min.y) as u32);

							let target = PostprocessTexture::from_share_target(post_target.clone(), wgpu::TextureFormat::pi_render_default());
							let final_draw = if let Some(draw_obj) = post_process.draw_final(
								&param.device,
								&param.queue,
								WorldMatrix::default().as_slice(),
								0.0,
								&param.atlas_allocator,
								&target,
								target_size,
								&param.post_resource.resources,
								&param.pipline_assets,
								wgpu::ColorTargetState {
									format: wgpu::TextureFormat::pi_render_default(),
									blend: Some(wgpu::BlendState {
										color: wgpu::BlendComponent {
											operation: wgpu::BlendOperation::Add,
											src_factor: wgpu::BlendFactor::One,
											dst_factor: wgpu::BlendFactor::Zero,
										},
										alpha: wgpu::BlendComponent {
											operation: wgpu::BlendOperation::Add,
											src_factor: wgpu::BlendFactor::One,
											dst_factor: wgpu::BlendFactor::Zero,
										},
									}),
									write_mask: wgpu::ColorWrites::ALL,
								},
								Some(pi_render::renderer::pipeline::DepthStencilState {
									format: wgpu::TextureFormat::Depth32Float,
									depth_write_enabled: true,
									depth_compare: wgpu::CompareFunction::GreaterEqual,
									stencil: wgpu::StencilState::default(),
									bias: pi_render::renderer::pipeline::DepthBiasState::default(),
								}),
								t_type.no_depth,
								wgpu::TextureFormat::pi_render_default(),
							) {
								Some(draw_obj)
							} else {
								None
							};
							self.render_target = Some(rt.clone());


							out.valid_rect = None;


							let exclude_to = ExcludeTo {
								to,
								query: &param.query_render_target,
								index: 0,
							};
							let final_target = render_target.get_or_create(
								&param.atlas_allocator,
								as_image,
								&param.cache_target,
								&param.as_image_mark_type,
								post_process_info,
								&t_type,
								16 * 1024 * 1024, // 默认最多缓存16M的target，可配置？TODO
								[&post_target].into_iter().chain(exclude_to), // 需要排除后继节点的缓存fbo
								true,
								is_steady.0,
							).unwrap();

							log::debug!("alloc outputtarget========{:?}", (self.pass2d_id, final_target.target().colors[0].0.id, final_target.rect()));
							// let final_target = param.atlas_allocator.allocate( 
							// 	target_size.0, 
							// 	target_size.1, 
							// 	t_type.has_depth, 
							// 	[post_target.clone()].iter()
							// );
							// log::warn!("build1========{:?}", (pass2d_id, &final_target.target().colors[0].0));

							if Share::ptr_eq(&final_target.target().colors[0].0, &post_target.target().colors[0].0) {
								panic!("pass!!! ========={:?}", pass2d_id);
							}

							out.target = Some(final_target);

							log::trace!("post1111============={:?}, {:?}", pass2d_id, final_draw.is_some());
							match final_draw {
								Some(r) => {
									fbo_info.post_draw = Some((post_draw.0, r));
								},
								None => fbo_info.post_draw = None,
							}
						}
					};
				} else {
					log::trace!("post222============={:?}", pass2d_id);
					out.target = r_target.clone();
				}
				// let t5 = std::time::Instant::now();
				// println!("build1============{:?}", (t2 - t1, t3 - t2, t4 - t3, t5 - t4));
			}
		}
		
		// let t6 = std::time::Instant::now();
		if let Some(as_image) = as_image {
			if as_image.level != pi_style::style::AsImage::Force {
				log::trace!("as_image=============== {:?}", (pass2d_id, as_image.level));
				// 每帧都清理掉render_target.target， 避免握住无法释放
				render_target.target = None;
			}
		}

		// if let Some(target) = &r_target {
		// 	// 旧的fbo与新的fbo不同， 或区域不同， 需要重新设置清屏实例数据
		// 	let mut is_set_clear = false;
		// 	if let Some(fbo) = &fbo_info.fbo {
		// 		let rect1 = fbo.rect_with_border();
		// 		let rect2 = target.rect_with_border();
		// 		if rect1 != rect2 || !Share::ptr_eq(&fbo.target().colors[0].0 , &target.target().colors[0].0) || camera.view_port != camera.old_view_port{
		// 			is_set_clear = true;
		// 		}
		// 	} else {
		// 		is_set_clear = true;
		// 	}
		// 	if is_set_clear {
		// 		// 重新设置清屏范围
		// 		let rect = target.rect_with_border();
		// 		let rect1 = target.rect();
		// 		let (x, x1, y, y1) = (
		// 			if offsetx == 0.0 {rect.min.x as f32}else {rect1.min.x as f32 - offsetx},
		// 			if render_target.bound_box.maxs.x == camera.view_port.maxs.x {rect.max.x as f32}else {rect1.max.x as f32 - (render_target.bound_box.maxs.x - camera.view_port.maxs.x)},
		// 			if render_target.bound_box.maxs.y == camera.view_port.maxs.y {rect.max.y as f32}else {rect1.max.y as f32 - (render_target.bound_box.maxs.y - camera.view_port.maxs.y)},
		// 			if offsety == 0.0 {rect.min.y as f32}else {rect1.min.y as f32 - offsety},
		// 		);
		// 		let (xmin, xmax, ymin, ymax) = (
		// 			x/target.target().width as f32 * 2.0 - 1.0,
		// 			x1/target.target().width as f32 * 2.0 - 1.0,
		// 			-(y/target.target().height as f32 * 2.0 - 1.0),
		// 			-(y1/target.target().height as f32 * 2.0 - 1.0), // y轴需要翻转
		// 		);

		// 		// if parent_pass2d_id.0.is_null() {
		// 		// 	log::debug!("clear_rect=============== {:?}", (pass2d_id, list0.clear_instance / 224, rect, (target.target().width, target.target().height), xmin, ymin, xmax, ymax, &camera.view_port, &render_target.bound_box, &rect));
		// 		// }
				
		// 		// set_matrix(
		// 		// 	&WorldMatrix::default(), 
		// 		// 	&Aabb2::new(Point2::new(xmin, ymin), 
		// 		// 	Point2::new(xmax, ymax)), 
		// 		// 	&mut param.instance_draw.instance_data.instance_data_mut(list0.clear_instance)
		// 		// );

		// 		param.instance_draw.instance_data.instance_data_mut(list0.clear_instance)
		// 			.set_data(&LayoutUniform(&[xmin, ymin, xmax - xmin, ymax - ymin]));
		// 		// param.instance_draw.instance_data.instance_data_mut(list0.clear_instance).set_data(&QuadUniform(&[
		// 		// 	xmin, ymin,
		// 		// 	xmin, ymax,			
		// 		// 	xmax, ymax,
		// 		// 	xmax, ymin,
		// 		// ]));
		// 	}
		// }
		
		// 旧的fbo输出与新的不同， 需要重新设置uv
		let has_custom_post = match as_image {
			Some(r) => !r.old_pass2d_graph_id.is_null(),
			None => false,
		};
		// 如果存在自定义后处理， 会在copy节点中比较
		if !has_custom_post {
			compare_target( &out.target, &mut out_target, Some(render_target), instance_index, &mut param.instance_draw);
			log::trace!("out.target======{:?}", (pass2d_id, r_target.is_some(), out.target.is_some()));
			out_target.0 = out.target.as_ref().map(|r| {Share::new(r.downgrade())}); // 设置到组件上， 后续批处理需要用到
		} 

		

		// if instance_index.start == 125 * 240 {
		// 	println!("visibility=============== {:?}", (pass2d_id, instance_index.start, visibility,  out.target.is_none(), list0.instance_range.len() > 0));
		// }
		fbo_info.fbo = r_target.as_ref().map(|r| {Share::new(r.downgrade())});
		// log::debug!("target==============={:?}", (pass2d_id, fbo_info.fbo.is_some(), camera.view_port));
		
		// if content_box.layout.width() >= 700.0 && content_box.layout.height() >= 910.0 {
		// 	println!("pass2, {:?}", (pass2d_id, fbo_info.out.is_some()));
		// }
		// let t7 = std::time::Instant::now();
		// use pi_slotmap::Key;
		// if pass2d_id.index() == 4 {
		// 	log::error!("id============{:?}", pass2d_id);
		// }
		
		Ok(())
	}

    fn run<'a>(
        &'a mut self,
        // world: &'a World,
        param: &'a Self::RunParam,
        _context: RenderContext,
        commands: ShareRefCell<CommandEncoder>,
        _id: Entity,
        _from: &'a [Entity],
        _to: &'a [Entity],
        // context: RenderContext,
        // mut commands: ShareRefCell<CommandEncoder>,
        // inputs: &'a [Self::Output],
    ) -> BoxFuture<'a, Result<(), String>> {
        let pass2d_id = self.pass2d_id;
		// let rt = self.rt.take();
		// let post_draw = self.post_draw.take();
		log::debug!("draw1==={:?}", (pass2d_id));
        Box::pin(async move {
			log::debug!("run0======{:?}", pass2d_id);
            // let query_param = query_param_state.get(world);
            // log::trace!(pass = format!("{:?}", pass2d_id).as_str(); "run graph node, ", param.surface.is_some());
			

			let draw_range = if EntityKey(pass2d_id).is_null() {
				param.instance_draw.draw_screen_range.clone()
			} else {
				let (camera, _render_target, _fbo_info) = match param.pass2d_query.get(pass2d_id) {
					Ok(r) => r,
					Err(_) => return Ok(()),
				};
				camera.draw_range.clone()
			};
			if draw_range.len() == 0 {
				return Ok(());
			}
			let surface = match param.post_target.tex_and_view(&param.surface) {
				(Some(_r), Some(r1)) => r1,
				_ => {
					return Ok(())
				}
			};
			
			// log::warn!("draw=========================");

			log::debug!("draw_elements======{:?}", (pass2d_id, &draw_range));
			let mut commands = commands.borrow_mut();

			let (mut rt, mut rp, mut pre_fbo_pass_id, mut fbo_view_port);
			let mut fbo_camera_viewport; 
			
			let mut i = draw_range.start;
			let defualt_clear = Some(wgpu::Operations {
				load: wgpu::LoadOp::Clear(wgpu::Color{r: 0.0, g: 0.0, b: 0.0, a: 0.0}),
				// load: wgpu::LoadOp::Load,
				store: wgpu::StoreOp::Store,
			});
			loop {
				if i >=  draw_range.end { // 超出渲染范围， 返回
					return Ok(());
				}
				let mut pass_query = Err(QueryError::NoMatchArchetype);
				let element = &param.instance_draw.draw_list[i];

				rt = if EntityKey(element.1).is_null() {
					
					RPTarget::Screen(surface, &None)
				} else {
					pass_query = param.pass2d_query.get(element.1);
					let fbo1 = match param.pass2d_query.get(element.1) {
						Ok(r) => if !r.0.is_render_own {
							// log::warn!("is_render_own false====================={:?}", element.1);
							// 自身不渲染， 则跳过
							i += 1;
							continue;
						} else {
							r.2
							// log::warn!("is_render_own true====================={:?}", element.1);
						}
						_ => continue,
					};
					match fbo1.fbo.as_ref() {
						Some(r) => {
							// log::warn!("create_rp0============={:?}", &r.target().colors[0].1);
							RPTarget::Fbo(r)
						},
						None => {
							// log::warn!("screen============={:?}", element.1);
							RPTarget::Screen(&surface, &param.screen.depth)
						}
					}
				};
				
				log::debug!("create_rp1============={:?}", (pass2d_id, &element.1, param.query_parent.get(element.1), &rt));
				rp = create_rp(
					&rt,
					&mut commands,
					defualt_clear);
				pre_fbo_pass_id = element.1;
				(fbo_view_port, fbo_camera_viewport) = if let Ok((camera, render_target, _)) = pass_query {
					let fbo_view_port= calc_view_port(&rt, &camera.view_port, &render_target.bound_box);
					let fbo_camera_viewport = &camera.view_port;
					let view_port = (
						(fbo_view_port.0 as f32 - fbo_camera_viewport.mins.x) + camera.view_port.mins.x,
						(fbo_view_port.1 as f32 - fbo_camera_viewport.mins.y) + camera.view_port.mins.y,
						camera.view_port.maxs.x - camera.view_port.mins.x,
						camera.view_port.maxs.y - camera.view_port.mins.y,
					);
					rp.set_viewport(view_port.0, view_port.1, view_port.2, view_port.3, 0.0, 1.0);
					// 清屏
					rp.set_scissor_rect(view_port.0 as u32, view_port.1 as u32, view_port.2 as u32, view_port.3 as u32);

					(fbo_view_port, fbo_camera_viewport)
				} else {
					(
						(param.screen.aabb.mins.x, param.screen.aabb.mins.y, param.screen.aabb.maxs.x - param.screen.aabb.mins.x, param.screen.aabb.maxs.y - param.screen.aabb.mins.y),
						&param.screen.aabb,
					)
				};
				break;
			}
			

			let mut pre_pass = EntityKey::null();
			let mut render_state = RenderState {
				reset: true,
				pipeline_changed: true,
				pipeline: param.instance_draw.default_pipelines.common_pipeline.clone(),
				texture: param.instance_draw.batch_texture.default_group(false),
			};
			

			// 本帧渲染是否设置过相机
			let mut camera_is_set = false;

			
			// let mut set_camera = false;
			
			// log::warn!("draw_list============={:?}", param.instance_draw.draw_list.len());
			// log::warn!("draw_list============={:?}", (param.instance_draw.draw_list.len(), &param.instance_draw.draw_list));
			// let mut ii = 0;
			let mut rp_reset = None;
			for i in i..draw_range.end {
				let element = &param.instance_draw.draw_list[i];
				// log::warn!("element============={:?}, {:?}", &element.1, &pre_fbo_pass_id);
				let mut pass_query = Err(QueryError::NoMatchArchetype);
				if let DrawElement::DrawPost(_post_range) = &element.0 {
					// 如果是后处理， 不需要在此处创建rp， 后处理本身会创建rp， 并且不能用element.1判断相机是否渲染自身， 因为一个DrawPost包含前面的多个pass的后处理
				} else if pre_fbo_pass_id != element.1 {
					// ii += 1;
					let t: RPTarget<'_> = if EntityKey(element.1).is_null() {
						// log::warn!("Screen=============depth none");
						RPTarget::Screen(&surface, &None)
					} else {
						pass_query = param.pass2d_query.get(element.1);
						let fbo1 = match pass_query {
							Ok(r) => if !r.0.is_render_own {
								// log::warn!("is_render_own false1====================={:?}", element.1);
								// 自身不渲染， 则跳过
								continue;
							} else {
								r.2
								// log::warn!("is_render_own true1====================={:?}", element.1);
							},
							_ => continue,
						};
						match fbo1.fbo.as_ref() {
							Some(r) => {
								// log::warn!("create_rp1============={:?}", (element.1, &r.target().colors[0].1));
								RPTarget::Fbo(r)
							},
							None => {
								// log::warn!("screen1============={:?}", element.1);
								RPTarget::Screen(&surface, &param.screen.depth)
							}
						}
					};

					log::debug!("create_rp2============={:?}", (pass2d_id, &element.1, param.query_parent.get(element.1), &t));
					{let _a = rp;} // 释放
					rp = create_rp(
						&t,
						&mut commands,
						if rp_reset.is_some() {
							let clear = rp_reset;
							rp_reset = None;
							clear
						} else {
							defualt_clear
						},
					);
					render_state.reset = true;
					rt = t;

					if let Ok((camera, render_target, _)) = pass_query {
						(fbo_view_port, fbo_camera_viewport) = (calc_view_port(&rt, &camera.view_port, &render_target.bound_box), &camera.view_port);
						// log::warn!("fbo_view_port============={:?}", (&element.1, fbo_view_port, &render_target.bound_box, &camera.view_port));
						let view_port = (
							(fbo_view_port.0 as f32 - fbo_camera_viewport.mins.x) + camera.view_port.mins.x,
							(fbo_view_port.1 as f32 - fbo_camera_viewport.mins.y) + camera.view_port.mins.y,
							camera.view_port.maxs.x - camera.view_port.mins.x,
							camera.view_port.maxs.y - camera.view_port.mins.y,
						);
						rp.set_viewport(view_port.0, view_port.1, view_port.2, view_port.3, 0.0, 1.0);
						// 清屏
						rp.set_scissor_rect(view_port.0 as u32, view_port.1 as u32, view_port.2 as u32, view_port.3 as u32);
					};
					pre_fbo_pass_id = element.1;
					
				}
				
				match &element.0 {
					DrawElement::DrawInstance { draw_state, pass, .. } => {
						// use pi_slotmap::Key;
						// if pass.index() == 67 {
							// log::debug!("draw_elements1======{:?}", (pass2d_id, element.1, draw_state.instance_data_range.start/224..draw_state.instance_data_range.end/224));
						// }
						// log::debug!("DrawInstance======={:?}, {:?}, {:?}, {:?}", pass, &draw_state.texture_bind_group, element.1, ( draw_state.instance_data_range.start/224..draw_state.instance_data_range.end/224));
						// log::debug!("DrawInstance======={:?}, {:?}, {:?}", pass, element.1, draw_state.instance_data_range.start/224..draw_state.instance_data_range.end/224);
						// 设置相机
						if EntityKey(element.1).is_null() {
							// 将根的内容拷贝到屏幕上
							if let Ok(view_port) = param.root_query1.get(*pass) {
								param.instance_draw.set_pipeline(&mut rp, draw_state, &mut render_state);
								// log::warn!("root view port: {:?}", (pass, element.1, &view_port));
								rp.set_viewport(view_port.mins.x, view_port.mins.y, view_port.maxs.x - view_port.mins.x, view_port.maxs.y - view_port.mins.y, 0.0, 1.0);
								// 如果没有设置相机， 则随便设置一个（这里仅仅是将根节点的内容拷贝到屏幕， 实际上不会用到相机， 但是为了统一pipeline， 需要设置一个）
								if !camera_is_set {
									let group = param.instance_draw.default_camera.get_group();
									rp.set_bind_group(CameraBind::set(), &**group.bind_group, group.offsets);
									// set_camera = true;
									camera_is_set = true;
								}
								param.instance_draw.draw(&mut rp, draw_state, &mut render_state);
							} else {
								unreachable!();
							}
						} else {
							if let Ok((camera, _render_target, _)) = param.pass2d_query.get(*pass) {
								if !camera.is_render_own {
									// log::debug!("is not active DrawInstance======={:?}, {:?}", pass, element.1);
									continue;
								}
								param.instance_draw.set_pipeline(&mut rp, draw_state, &mut render_state);
								if pre_pass != EntityKey(*pass) {
									log::trace!("change pass======{:?}", pass);
									if let Some(c) = &camera.bind_group {
										c.set(&mut rp, CameraBind::set());
										// set_camera = true;
									}
									let view_port = (
										(fbo_view_port.0 as f32 - fbo_camera_viewport.mins.x) + camera.view_port.mins.x,
										(fbo_view_port.1 as f32 - fbo_camera_viewport.mins.y) + camera.view_port.mins.y,
										camera.view_port.maxs.x - camera.view_port.mins.x,
										camera.view_port.maxs.y - camera.view_port.mins.y,
									);
	
									// let view_port = calc_view_port(&rt, &camera.view_port, &render_target.bound_box);
									// log::warn!("DrawInstance view port: {:?}", (pass, element.1, view_port, camera.view_port, &fbo_camera.view_port, &fbo_view_port));
									rp.set_viewport(view_port.0, view_port.1, view_port.2, view_port.3, 0.0, 1.0);
									pre_pass = EntityKey(*pass);
								}
								// if pass.index() == 67 {
									// log::debug!("draw_elements2======{:?}", (pass2d_id, element.1, draw_state.instance_data_range.start/224..draw_state.instance_data_range.end/224));
								// }
								param.instance_draw.draw(&mut rp, draw_state, &mut render_state);
								
							} else {
								unreachable!();
							}
						}
						
						// log::trace!("draw_state========={:?}", draw_state);
						// if !set_camera{
						// 	log::warn!("DrawInstance!============{:?}", (pass, pre_pass, render_state.reset));
						// }	
					},
					DrawElement::DrawPost(post_range) => {
						log::trace!("post1============={:?}", post_range);
						// log::warn!("DrawPost======{:?}", element.1);
						// 处理后处理
						for post_pass_id in param.instance_draw.posts[post_range.clone()].iter() {
							if let Ok((camera, _render_target, _)) = param.pass2d_query.get(*post_pass_id) {
								// 如果目标fbo对应的相机未激活, 不需要渲染
								if !camera.is_render_own {
									continue;
								}
							}
							let (fbo, out_target) = param.fbo_query.get(*post_pass_id).unwrap(); 
							log::trace!("post============={:?}", (post_pass_id, fbo.post_draw.is_some(), out_target.0.is_some()));
							if let (Some((front_draw, final_draw)), Some(final_target)) = (&fbo.post_draw, &out_target.0) {
								log::trace!("post0============={:?}", post_pass_id);
								let post_process = if let Ok(post_process) = param.post_query.get(*post_pass_id) {
									post_process
								} else {
									log::trace!("post1============={:?}", post_pass_id);
									continue;
								};

								
								// log::warn!("post============={:?}", post_pass_id);
								{
									// log::warn!("create_rp post!!!!!!!=============");
									let _a = rp;
								}
								// log::warn!("front_draw===={:?}, {:?}", final_draw, post_pass_id);
								// front_draw
								post_process.draw_front(
									&mut commands,
									&front_draw,
								);

								// final_draw
								let render_target_rect = final_target.rect();
								rp = create_rp_for_fbo1(final_target, &mut commands, None); // 后处理是不需要清屏的， 但是据说清屏对移动端更友好？（TODO）
								log::debug!("create_rp post============={:?}", (post_pass_id, &final_target.target().colors[0].1));
								let view_port = (
									render_target_rect.min.x as f32, 
									render_target_rect.min.y as f32,
									render_target_rect.max.x as f32 - render_target_rect.min.x as f32, 
									render_target_rect.max.y as f32 - render_target_rect.min.y as f32
								);
								// log::warn!("post view port: {:?}", (element.1, &view_port));
								rp.set_viewport(view_port.0, view_port.1, view_port.2, view_port.3, 0.0, 1.0);
								rp.set_scissor_rect(view_port.0 as u32, view_port.1 as u32, view_port.2 as u32, view_port.3 as u32);
								final_draw.draw(&mut rp);

								rt = RPTarget::Fbo(final_target);
								// log::warn!("final_draw===={:?}, {:?}", final_draw, view_port);
							}
						}
						render_state.reset = true;
					},
					DrawElement::GraphDrawList {id, pass, .. } => {
						let camera = if let Ok((camera, _render_target, _)) = param.pass2d_query.get(*pass) {
							// 如果目标fbo对应的相机未激活, 不需要渲染
							if !camera.is_render_own {
								continue;
							}
							camera
						} else {
							continue;
						};

						let root = match param.layer_query.get(*pass) {
							Ok(r) => r.root(),
							Err(_) => continue,
						};
						if let Some(entitys) = param.render_cross_entitys.0.get(&id.0) {
							// 需要重新创建rp， 清理深度
							{let _a = rp;}
							// drawlist
							rp = create_rp(
								&rt,
								&mut commands,
								None,
							);

							let view_port_size = match param.quad.get(root) {
								Ok(r) => (r.mins.x, r.mins.y, r.maxs.x - r.mins.x, r.maxs.y - r.mins.y),
								Err(_) => { continue },
							};
							let view_port_node = match param.quad.get(id.0) {
								Ok(r) => (r.mins.x, r.mins.y, r.maxs.x - r.mins.x, r.maxs.y - r.mins.y),
								Err(_) => { continue },
							};
							let view_port_node = (view_port_node.0 / view_port_size.2, view_port_node.1 / view_port_size.3, view_port_node.2 / view_port_size.2, view_port_node.3 / view_port_size.3);

							for entity in entitys.iter() {
								if let Ok(draw_list) = param.render_cross_query.get(*entity) {
									let svp = &draw_list.draw_list.viewport;
									let view_port = (
										svp.0 * view_port_node.2 + view_port_node.0,
										svp.1 * view_port_node.3 + view_port_node.1,
										svp.2 * view_port_node.2,
										svp.3 * view_port_node.3,
									);
									let cx = camera.view_port.mins.x;
									let cy = camera.view_port.mins.y;
									let cw = camera.view_port.maxs.x - camera.view_port.mins.x;
									let ch = camera.view_port.maxs.y - camera.view_port.mins.y;
									let view_port = (
										(fbo_view_port.0 as f32 - fbo_camera_viewport.mins.x) + cx + view_port.0 * cw,
										(fbo_view_port.1 as f32 - fbo_camera_viewport.mins.y) + cy + view_port.1 * ch,
										cw * view_port.2,
										ch * view_port.3,
									);

									// log::error!("viewport: {:?} fbo_view_port {:?}, fbo_camera_viewport: {:?}, camera.view_port: {:?}, ", svp, fbo_view_port, fbo_camera_viewport.mins, (camera.view_port.mins, camera.view_port.maxs));
									// log::warn!("viewport=============={:?}, {:?}", &svp, view_port);
									// viewport

									// let view_port = calc_view_port(&rt, &camera.view_port, &render_target.bound_box);
									// log::warn!("DrawInstance view port: {:?}", (pass, element.1, view_port, camera.view_port, &fbo_camera.view_port, &fbo_view_port));
									// 自身及所有递归父节点不可渲染， 否则，渲染结果异常
									// 不可超过任何递归父的裁剪范围， 否则， 渲染异常
									// rp.set_viewport(scene_view_port.0 - fbo_view_port.0 as f32, scene_view_port.1 - fbo_view_port.1 as f32, scene_view_port.2, scene_view_port.3, svp.4, svp.5);
									rp.set_viewport(view_port.0, view_port.1, view_port.2, view_port.3, 0.0, 1.0);
									rp.set_scissor_rect(view_port.0 as u32, view_port.1 as u32, view_port.2 as u32, view_port.3 as u32);

									pi_render::renderer::draw_obj_list::DrawList::render(draw_list.draw_list.list.as_slice(), &mut rp);
								}
							}
							// 结束后， 重置rp状态， 后续渲染也需要清理深度
							pre_fbo_pass_id = Null::null();
							rp_reset = Some(wgpu::Operations {
								load: wgpu::LoadOp::Load,
								store: wgpu::StoreOp::Store,
							});
							render_state.reset = true;
							rt = RPTarget::None;
							pre_pass = Null::null();
						}
					},
					
				}
			}

            Ok(())
        })
    }
}

#[derive(Clone)]
pub enum RenderPassTarget {
    Fbo(ShareTargetView),
    // Screen(&'a ScreenTexture, &'a Option<Handle<RenderRes<wgpu::TextureView>>>),
	Screen
}

#[derive(Clone, Debug)]
pub enum RPTarget<'a> {
    Fbo(&'a ShareTargetView),
    Screen(&'a wgpu::TextureView, &'a Option<Handle<RenderRes<wgpu::TextureView>>>),
	None,
}

impl<'a> RPTarget<'a>{
	fn eq(&self, other: &RPTarget<'a>) -> bool {
		match (self, other) {
		    (RPTarget::Fbo(a), RPTarget::Fbo(b)) => Share::ptr_eq(&a.target().colors[0].0, &b.target().colors[0].0),
			(RPTarget::Screen(_, None), RPTarget::Screen(_, None)) | (RPTarget::Screen(_, Some(_)), RPTarget::Screen(_, Some(_)))  => true,
			_ => false
		}
	}
}

// 返回renderpass， view_port， clear_port
pub fn create_rp<'a>(
    rt: &RPTarget<'a>,
    commands: &'a mut CommandEncoder,
    ops: Option<wgpu::Operations<wgpu::Color>>,
) -> RenderPass<'a> {
    match rt {
        RPTarget::Screen(surface, depth) => {
            create_screen_rp(surface, depth, commands)
        }
        RPTarget::Fbo(rt) => {
            // 渲染到临时的fbo上
            // let mut r = last_rt.target.as_ref().unwrap();
            // if let Some(t) = rt {
            //     r = t;
            // }
			// fbo永远不清屏
            create_rp_for_fbo1(rt, commands, ops)
        }
		_ => unreachable!()
    }
}
// 返回renderpass， view_port， clear_port
pub fn create_screen_rp<'a>(
    surface: &'a wgpu::TextureView,
	depth: &'a Option<Handle<RenderRes<wgpu::TextureView>>>,
    commands: &'a mut CommandEncoder,
    // target_view_port: &Aabb2, // 渲染目标对应的view_port;
    // last_rt: &'a RenderTarget,
    // surface: &'a ScreenTexture,
    // ops: Option<wgpu::Operations<wgpu::Color>>,
) -> RenderPass<'a> {
	log::trace!("create_screen_rp===={:?}", depth.is_some());
	// 渲染到屏幕上
	commands.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: None,
		color_attachments: &[Some(wgpu::RenderPassColorAttachment {
			resolve_target: None,
			ops: wgpu::Operations {
				// load: wgpu::LoadOp::Clear(wgpu::Color{r: 0.0, g: 0.0, b: 0.0, a: 1.0}),
				load: wgpu::LoadOp::Load,
				store: wgpu::StoreOp::Store,
			},
			view: surface,
		})],
		depth_stencil_attachment:  match depth {
			Some(r) => Some(wgpu::RenderPassDepthStencilAttachment {
				stencil_ops: None,
				depth_ops: Some(wgpu::Operations {
					load: wgpu::LoadOp::Clear(0.0),
					store: wgpu::StoreOp::Discard,
				}),
				view: r,
			}),
			None => None,
		},
		timestamp_writes: None,
		occlusion_query_set: None,
	})
}

#[inline]
pub fn calc_view_port<'a>(
	rt: &RPTarget,
	view_port: &Aabb2,
    target_view_port: &Aabb2,
) -> (f32, f32, f32, f32) {
	match rt {
        RPTarget::Screen(_surface, _depth) => {
            (
				view_port.mins.x,
				view_port.mins.y,
				view_port.maxs.x - view_port.mins.x,
				view_port.maxs.y - view_port.mins.y,
			)
        }
        RPTarget::Fbo(rt) => calc_fbo_view_port(rt, view_port, target_view_port),
		_ => unreachable!()
    }
}

pub fn calc_fbo_view_port<'a>(
	rt: &'a ShareTargetView,
	view_port: &Aabb2,
    target_view_port: &Aabb2,
) -> (f32, f32, f32, f32) {
	// fbo永远不清屏
	let rect = rt.rect();
	let (offsetx, offsety) = (view_port.mins.x - target_view_port.mins.x, view_port.mins.y - target_view_port.mins.y);
	(
		rect.min.x as f32 + offsetx,
		rect.min.y as f32 + offsety,
		view_port.maxs.x - view_port.mins.x,
		view_port.maxs.y - view_port.mins.y,
	)
}

pub fn create_rp_for_fbo1<'a>(
	r: &'a ShareTargetView,
	commands: &'a mut CommandEncoder,
	ops: Option<wgpu::Operations<wgpu::Color>>,) -> RenderPass<'a> {
	let ops = match ops {
		Some(r) => r,
		None => wgpu::Operations {
			// load: wgpu::LoadOp::Clear(wgpu::Color{r: 0.0, g: 0.0, b: 0.0, a: 0.0}),
			load: wgpu::LoadOp::Load,
			store: wgpu::StoreOp::Store,
		},
	};

	log::trace!("create_rp_for_fbo1===={:?}", r.target().depth.is_some());
	commands.begin_render_pass(&wgpu::RenderPassDescriptor {
		label: None,
		color_attachments: r
			.target()
			.colors
			.iter()
			.map(|view| {
				Some(wgpu::RenderPassColorAttachment {
					resolve_target: None,
					ops,
					view: &view.0,
				})
			})
			.collect::<Vec<Option<wgpu::RenderPassColorAttachment>>>()
			.as_slice(),
		depth_stencil_attachment: match &r.target().depth {
			Some(r) => Some(wgpu::RenderPassDepthStencilAttachment {
				stencil_ops: None,
				depth_ops: Some(wgpu::Operations {
					load: wgpu::LoadOp::Clear(0.0),
					store: wgpu::StoreOp::Store,
				}),
				view: &r.0,
			}),
			None => None,
		},
		timestamp_writes: None,
		occlusion_query_set: None,
	})
}

pub fn create_rp_for_fbo<'a>(
    r: &'a ShareTargetView,
    commands: &'a mut CommandEncoder,
    view_port: &Aabb2,
    target_view_port: &Aabb2,
    ops: Option<wgpu::Operations<wgpu::Color>>,
) -> (RenderPass<'a>, (f32, f32, f32, f32), (f32, f32, f32, f32), (f32, f32)) {
    let ops = match ops {
        Some(r) => r,
        None => wgpu::Operations {
            // load: wgpu::LoadOp::Clear(wgpu::Color{r: 0.0, g: 0.0, b: 0.0, a: 0.0}),
            load: wgpu::LoadOp::Load,
            store: wgpu::StoreOp::Store,
        },
    };
    let rp = commands.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: r
            .target()
            .colors
            .iter()
            .map(|view| {
                Some(wgpu::RenderPassColorAttachment {
                    resolve_target: None,
                    ops,
                    view: &view.0,
                })
            })
            .collect::<Vec<Option<wgpu::RenderPassColorAttachment>>>()
            .as_slice(),
        depth_stencil_attachment: match &r.target().depth {
            Some(r) => Some(wgpu::RenderPassDepthStencilAttachment {
                stencil_ops: None,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0.0),
                    store: wgpu::StoreOp::Store,
                }),
                view: &r.0,
            }),
            None => None,
        },
		timestamp_writes: None,
        occlusion_query_set: None,
    });
    let rect = r.rect();
    let (offsetx, offsety) = (view_port.mins.x - target_view_port.mins.x, view_port.mins.y - target_view_port.mins.y);
    let view_port_ = (
        rect.min.x as f32 + offsetx,
        rect.min.y as f32 + offsety,
        view_port.maxs.x - view_port.mins.x,
        view_port.maxs.y - view_port.mins.y,
    );
    // 如果
    let scissor = if target_view_port.mins.x == view_port.mins.x
        && target_view_port.maxs.x == view_port.maxs.x
        && target_view_port.mins.y == view_port.mins.y
        && target_view_port.maxs.y == view_port.maxs.y
    {
        // 如果target对应的视口区域跟当前需要渲染的视口区域一样，则设置裁剪口为border区域（因为这很可能是第一次渲染该target，分配出来的fbo中的数据是随机的，如果不清理边框区域，边缘可能会有黑线）
       let rect_border: &guillotiere::euclid::Box2D<i32, guillotiere::euclid::UnknownUnit> = r.rect_with_border();
	//    log::warn!("rect_with_border========{:?}, {:?}", rect, rect_border);
	   (
        rect_border.min.x as f32,
        rect_border.min.y as f32,
        (rect_border.max.x - rect_border.min.x) as f32,
        (rect_border.max.y - rect_border.min.y) as f32,
    )
    } else {
		// log::warn!("rect_with_border1========{:?}, {:?}, {:?}", rect, target_view_port, view_port);
        // 否则为视口区域
        view_port_
    };

    (rp, view_port_, scissor, (offsetx, offsety))
}

// fn calc_scissor(r: & ShareTargetView, view_port: &Aabb2, target_view_port: &Aabb2) -> (f32, f32, f32, f32) {
// 	if target_view_port.mins.x == view_port.mins.x
// 	&& target_view_port.maxs.x == view_port.maxs.x
// 	&& target_view_port.mins.y == view_port.mins.y
// 	&& target_view_port.maxs.y == view_port.maxs.y
// 	{
// 		// 如果target对应的视口区域跟当前需要渲染的视口区域一样，则设置裁剪口为border区域（因为这很可能是第一次渲染该target，分配出来的fbo中的数据是随机的，如果不清理边框区域，边缘可能会有黑线）
// 		let rect_border: &guillotiere::euclid::Box2D<i32, guillotiere::euclid::UnknownUnit> = r.rect_with_border();
// 		//    log::warn!("rect_with_border========{:?}, {:?}", rect, rect_border);
// 		(
// 		rect_border.min.x as f32,
// 		rect_border.min.y as f32,
// 		(rect_border.max.x - rect_border.min.x) as f32,
// 		(rect_border.max.y - rect_border.min.y) as f32,
// 		)
// 	} else {
// 		// log::warn!("rect_with_border1========{:?}, {:?}, {:?}", rect, target_view_port, view_port);
// 		// 否则为视口区域
// 		calc_fbo_view_port(r, view_port, target_view_port)
// 	}
// }


impl RenderTarget {
    // 返回(渲染目标, 是否使用了新的渲染目标)
    // 如果未分配新的渲染目标，渲染时应该做脏更
    pub fn get_or_create<'s, G: GetTargetView, T: Iterator<Item=G>>(
        &'s mut self,
        atlas_allocator: &SafeAtlasAllocator,
        as_image: Option<&AsImage>,
        assets: &TargetCacheMgr,
        as_image_mark_type: &RenderContextMarkType<AsImage>,
        post_info: &PostProcessInfo,
        t_type: &DynTargetType,
        max_cache: usize,
        exclude: T,
        by_catch: bool,
		is_steady: bool,
    ) -> Option<Share<SafeTargetView>> {
        if by_catch {
			match &self.target {
				Some(r) => {
					return Some(r.clone())
				},
				// StrongTarget::Raw(r) => return Some(r.0.clone()),
				None => {
					// 从缓存中取到
					match &self.cache {
						RenderTargetCache::None => (),
						RenderTargetCache::Strong(droper) => return Some(droper.clone()),
						RenderTargetCache::Weak(weak) => {
							if let Some(droper) = weak.upgrade() {
								self.target = Some(droper.clone());
								return Some(droper.clone());
							}
						},
					};
					let width = (self.bound_box.maxs.x - self.bound_box.mins.x).ceil() as u32;
					let height = (self.bound_box.maxs.y - self.bound_box.mins.y).ceil() as u32;

					if width == 0 || height == 0 {
						return None;
					}

					let as_image = match as_image {
						Some(r) => r.level.clone(),
						None => pi_style::style::AsImage::None,
					};

					// println!("get_width======: {:?}",( width, height, assets.assets.size(), max_cache));

					let capacity_overflow = assets.0.size() as u32 + width * height * 4 > max_cache as u32;
					// 如果设置节点为建议缓存，在显存已经超出max_cache的情况下， 不为其分配target， 该相机下的物体直接渲染到父target上
					if AsImage1::Advise == as_image && post_info.is_not_only_as_image(as_image_mark_type) && capacity_overflow
					{
						return None;
					};

					// 分配渲染目标
					let t = CacheTarget(atlas_allocator.allocate(width, height, t_type.has_depth, exclude));
					match (as_image, is_steady) {
						(AsImage1::None, false) => {
							
							
							return Some(t.0);
							// // 放入资产管理器，由资产管理器管理
							// if capacity_overflow {
							// 	// self.target = StrongTarget::Raw(t.clone());
							// 	return Some(t.0);
							// } else {
							// 	let t = assets.push(t.clone());
							// 	// self.target = Some(t.clone());
							// 	return Some(t.0.clone());
							// }
							
						},
						r => {
							assets.0.push(t.clone());
							match r {
								(AsImage1::Advise, _) | (_, true) => {
									self.target = Some(t.0.clone());
									self.cache = RenderTargetCache::Weak(Share::downgrade(&t.0))
								},
								(AsImage1::Force, _) => {
									self.target = Some(t.0.clone());
									self.cache = RenderTargetCache::Strong(t.0.clone())
								},
								_ => (),
							};
							// self.target = Some(t.clone());
							return Some(t.0);
						}
					};
					
					
				}
			}
		} else {
			let width = (self.bound_box.maxs.x - self.bound_box.mins.x).ceil() as u32;
			let height = (self.bound_box.maxs.y - self.bound_box.mins.y).ceil() as u32;

			if width == 0 || height == 0 {
				return None;
			}
			Some(atlas_allocator.allocate(width, height, t_type.has_depth, exclude))
		}
    }
}


pub fn is_only_one_pass<'a>(from: &[Entity], query: &'a Query<'static, &'static mut SimpleInOut>, instance_draw: &InstanceContext, instance_range: &Range<usize>, view_port_w: u32, view_port_h: u32) -> Option<&'a SimpleInOut> {
	if from.len() == 1 && instance_range.len() == instance_draw.instance_data.alignment {
		// 如果只有一个输入，并且draw2dList中也只存在一个渲染对象(该渲染对象一定是将输入fb拷贝到目标上)
		// 此时， 可直接将输入作为输出
		if let Ok(input_fbo) = query.get(from[0]) {
			if let Some(r) = &input_fbo.target {
				// let (w, h) = match input_fbo.valid_rect {
				// 	Some(rect) => (rect.2, rect.3),
				// 	None => (r.target().width, r.target().height),
				// };
				let (w, h) = (r.target().width, r.target().height);
				if w == view_port_w && h == view_port_h {
					return Some(input_fbo);
				}
			}
		}
		
	}
	None
}

// 用于将外部系统的图节点输出的fbo， 拷贝到RenderTarget1中， 后续才能正常渲染
pub struct CustomCopyNode(pub Entity/*做自定义后处理效果的实体id*/);
impl CustomCopyNode {
	pub fn new(id: Entity) -> Self {
		Self(id)
	}
}

impl Node for CustomCopyNode {
    // type Input = SimpleInOut;
    // type Output = SimpleInOut;

	type BuildParam = (
		Query<'static, (&'static mut RenderTarget1, Option<&'static RenderTarget>, &'static InstanceIndex)>, 
		SingleResMut<'static, InstanceContext>,
		Query<'static, &'static mut SimpleInOut>, 
	);
    type RunParam = ();

	type ResetParam = Query<'static, &'static mut SimpleInOut>;
	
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

	/// 用于给pass2d分配fbo
	fn build<'a>(
		&'a mut self,
		// world: &'a mut pi_world::world::World,
		param: &'a mut Self::BuildParam,
		_context: pi_bevy_render_plugin::RenderContext,
		_id: Entity,
		_from: &'a [Entity],
		_to: &'a [Entity],
	) -> Result<(), String> {
		log::debug!("_from==============={:?}", (self.0, _id, _from));
		let mut target = None;
		if _from.len() == 1 {
			// log::warn!("_from!!!!==============={:?}", (_id, param.2.get_mut(_from[0]).is_ok()));
			if let Ok(r) = param.2.get_mut(_from[0]) {
				target = r.target.clone()
			}
		}

		if let Ok((mut out_target, render_target, instance_index)) = param.0.get_mut(self.0) {
			// 后处理节点输出缺失时（典型场景：pass2d 缓存命中，后处理被跳过，effect 节点输出 None），
			// 回退到 pass2d 自身的 RenderTarget。缓存命中时 pass2d 的 RenderTarget.target 即为缓存的后处理结果，
			// 直接使用它拷贝，避免下游因 target=None 被 set_invaild(true) 而整块消失。
			let effective = target.clone().or_else(|| render_target.and_then(|rt| rt.target.clone()));
			// 比较target是否发生改变， 如果发生改变， 需要重新批处理
			compare_target(&effective, out_target.bypass_change_detection(), render_target, instance_index, &mut param.1);
			
			out_target.0 = effective.as_ref().map(|r| {Share::new(r.downgrade())});
		}
		log::debug!("custom build=================entity: {:?}, id: {:?}, from: {:?}, has_target: {:?}", &self.0, _id, _from, &target.is_some());
		Ok(())
    }

    fn run<'a>(
        &'a mut self,
        // world: &'a World,
        _param: &'a Self::RunParam,
        _context: RenderContext,
        _commands: ShareRefCell<CommandEncoder>,
        _id: Entity,
        _from: &'a [Entity],
        _to: &'a [Entity],
        // context: RenderContext,
        // mut commands: ShareRefCell<CommandEncoder>,
        // inputs: &'a [Self::Output],
    ) -> BoxFuture<'a, Result<(), String>> {
        unreachable!()
    }
	
	
}

fn compare_target(
	target: &Option<ShareTargetView>, 
	out_target: &mut RenderTarget1, 
	render_target: Option<&RenderTarget>, 
	instance_index: &InstanceIndex, 
	instance_context: &mut InstanceContext,
	// node: GraphNodeId,
) {
	// if !node.is_null() {
	// 	log::warn!("input============{:?}", (node, target.is_some()));
	// }
	// 选择一个有效的实例范围：优先使用透明实例，没有透明实例时使用不透明实例。
	// InstanceIndex 的 opacity/transparent 只是实例 buffer 中的一段连续区间。
	let index = if instance_index.transparent.is_null() {
		&instance_index.opacity
	} else {
		&instance_index.transparent
	};
	// has_instance 表示这段区间里确实至少有一个可渲染实例：
	// start 不是 Null，且 end > start。为 false 时没有实例数据可以写 UV。
	let has_instance = !index.start.is_null() && index.end > index.start;
	if let Some(target) = &target {
		// 比较最终 uv， 不同才更新实例数据， 避免无意义的显卡上传。
		// target_changed 只在没有实例、无法写 UV 时用于决定是否 rebatch；
		// 有实例时 UV 是否更新只看 old_uv 和新 uv 的比较结果。
		let mut target_changed = false;
		if let Some(fbo) = &out_target.0 {
			if !Share::ptr_eq(&fbo.target().colors[0].0, &target.target().colors[0].0) {
				instance_context.rebatch = true; // 设置rebatch为true， 使得后续重新进行批处理
				target_changed = true;
			}
			if fbo.rect_normalize() != target.rect_normalize() {
				target_changed = true;
			}
		} else {
			instance_context.rebatch = true; // 设置rebatch为true， 使得后续重新进行批处理
			target_changed = true;
		}
		// 有实例数据时才计算并写入最终 UV；没有实例时不能 set_data。
		if has_instance {
			// 计算最终 uv：rect_normalize 加上 accurate_bound_box 的亚像素修正
			let mut uv_box = target.rect_normalize();
			let rect = target.rect().size();
			let (t_w, t_h) = (target.target().width, target.target().height);
			let (w, h) = (rect.width as f32 / t_w as f32, rect.height as f32 / t_h as f32);
			if let Some(render_target) = render_target {
				let mins = &render_target.accurate_bound_box.mins;
				let maxs = &render_target.accurate_bound_box.maxs;
				uv_box[0] += mins.x * w;
				uv_box[1] += mins.y * h;
				uv_box[2] += maxs.x * w;
				uv_box[3] += maxs.y * h;
			}
			let mut old_uv = [0.0f32; 4];
			let instance_data = &mut instance_context.instance_data;
			{
				let data = instance_data.instance_data_mut(index.start);
				data.get_data(&mut UvUniformMut(&mut old_uv));
			}
			if old_uv != uv_box {
				instance_data
					.instance_data_mut(index.start)
					.set_data(&UvUniform(uv_box.as_slice()));
				log::debug!("set uv, instance_index: {:?}, old_uv: {:?}, rect_normalize: {:?}, uv_box: {:?}, target_rect: {:?}, accurate_bound_box: {:?}, target_id: {:?}", instance_index, old_uv, target.rect_normalize(), uv_box, target.rect(), render_target.map(|r| &r.accurate_bound_box), target.target().colors[0].0.id);
			}
		} else if target_changed {
			instance_context.rebatch = true; // 设置rebatch为true， 使得后续重新进行批处理
		}
	} else if out_target.0.is_some() {
		// 旧的fbo存在， 新的fbo不存在，设置rebatch为true， 使得后续重新进行批处理
		instance_context.rebatch = true;
	}

	
	// 设置实例是否可见
	if has_instance {
		// 没有分配fbo，设置将渲染无效
		set_invaild(target.is_none(), &mut instance_context.instance_data.instance_data_mut(index.start));
	}
}