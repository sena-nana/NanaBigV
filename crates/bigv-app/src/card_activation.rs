//! 当前固定的 NanaUI 版本没有给 [`InteractiveCard`] 注册激活处理，点击和回车
//! 都不会发出 [`Activate`]。这里按扩展接口补上；升级后若重复注册会直接报错。

use nana_ui::runtime::{
    Activate, AppContext, Entity, ExtensionRegistrar, FrameworkError, InteractiveCard, UiExtension,
};

pub struct CardActivation;

impl UiExtension for CardActivation {
    fn name(&self) -> &'static str {
        "bigv.card-activation"
    }

    fn install(&self, registrar: &mut ExtensionRegistrar) -> Result<(), FrameworkError> {
        registrar.register_activation::<InteractiveCard>(activate)
    }
}

fn activate(cx: &mut AppContext, card: Entity<InteractiveCard>) -> Result<bool, FrameworkError> {
    cx.update_component(card, |card, cx| {
        let active = !card.disabled;
        if active {
            cx.emit(Activate);
        }
        active
    })
}
