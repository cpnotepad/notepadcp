// SPDX-License-Identifier: MIT
#![cfg_attr(target_arch = "wasm32", no_std)]

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
#[cfg(target_arch = "wasm32")]
fn upper(bytes: &mut [u8], len: usize) -> Option<usize> {
    bytes.get_mut(..len)?.make_ascii_uppercase();
    Some(len)
}
#[cfg(target_arch = "wasm32")]
notepadcp_plugin_sdk::selection_plugin!(262144; upper_ascii => upper);
