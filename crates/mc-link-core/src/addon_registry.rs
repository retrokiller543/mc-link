use std::fmt::Debug;
use std::pin::Pin;
use std::future::Future;
use crate::traits::AddonInfo;
use crate::traits::minecraft_addon::{Item, SupportedItems};

pub struct MinecraftAddonDescriptor {
    /// Human-readable type name for debugging
    pub type_name: &'static str,
    #[cfg(debug_assertions)]
    pub addon_info_type: &'static str,
    pub added_by: &'static str,
    pub file: &'static str,
    
    pub relative_path: &'static str,
    pub supported_items: &'static [SupportedItems],
    pub cache_namespace: &'static str,

    pub is_valid_item: fn(&Item) -> bool,
    pub scan_item: fn(&Item) -> Pin<Box<dyn Future<Output = crate::Result<Box<dyn AddonInfo>>> + Send>>,
    /// Check if this descriptor supports the given addon info type
    pub supports_info_type: fn(&dyn AddonInfo) -> bool,
}

// Manual implementation because function pointers don't implement PartialEq/Hash
impl PartialEq for MinecraftAddonDescriptor {
    fn eq(&self, other: &Self) -> bool {
        // Compare by static pointer address - each registration creates a unique static instance
        std::ptr::eq(self, other)
    }
}

impl Eq for MinecraftAddonDescriptor {}

impl std::hash::Hash for MinecraftAddonDescriptor {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        // Hash the pointer address
        std::ptr::hash(self, state);
    }
}

impl Debug for MinecraftAddonDescriptor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MinecraftAddonDescriptor")
            .field("type_name", &self.type_name)
            .field("relative_path", &self.relative_path)
            .field("supported_items", &self.supported_items)
            .field("cache_namespace", &self.cache_namespace)
            .field("added_by", &self.added_by)
            .field("file", &self.file)
            .finish()
    }
}

inventory::collect!(MinecraftAddonDescriptor);

#[macro_export]
macro_rules! register_minecraft_addon {
    ($ty:ty) => {
        inventory::submit! {
            $crate::MinecraftAddonDescriptor {
                type_name: std::any::type_name::<$ty>(),
                #[cfg(debug_assertions)]
                addon_info_type: std::any::type_name::<<$ty as $crate::traits::MinecraftAddon>::Info>(),
                added_by: module_path!(),
                file: file!(),
                
                relative_path: <$ty>::RELATIVE_PATH,
                supported_items: <$ty>::SUPPORTED_ITEMS,
                cache_namespace: <$ty>::CACHE_NAMESPACE,
                is_valid_item: |item| <$ty>::is_valid_item(item),
                scan_item: |item| {
                    let item = item.clone();
                    
                    Box::pin(async move {
                        let result = <$ty>::scan_item(&item).await;
                        result.map(|info| Box::new(info) as Box<dyn $crate::traits::AddonInfo>)
                    })
                },
                supports_info_type: |info| <$ty>::supports_info_type(info),
            }
        }
    };
}
