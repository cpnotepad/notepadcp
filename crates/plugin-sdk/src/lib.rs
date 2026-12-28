//! Helpers for NotepadCP's import-free Wasm selection command ABI.
#![no_std]

/// Current declarative manifest capability level; legacy SDK 1 packages remain compatible.
pub const MANIFEST_SDK_VERSION: u16 = 2;

/// Defines a single private guest buffer and exports named selection commands.
///
/// Each command takes a mutable UTF-8 buffer and input byte length and returns
/// the output byte length or None to decline. The host validates UTF-8 again.
#[macro_export]
macro_rules! selection_plugin {
    ($capacity:literal; $($export:ident => $handler:path),+ $(,)?) => {
        #[cfg(not(all(target_arch = "wasm32", target_os = "unknown", not(target_feature = "atomics"))))]
        compile_error!("selection_plugin! is only for single-threaded wasm32-unknown-unknown");
        const CAPACITY: usize = $capacity;
        const _: () = assert!(CAPACITY > 0 && CAPACITY <= 1024 * 1024);
        static mut NCP_BYTES: [u8; CAPACITY] = [0; CAPACITY];

        #[unsafe(no_mangle)]
        pub extern "C" fn ncp_buffer() -> i32 {
            core::ptr::addr_of_mut!(NCP_BYTES) as usize as i32
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn ncp_capacity() -> i32 { CAPACITY as i32 }

        $(
            /// # Safety
            /// One non-reentrant call per guest instance at a time.
            #[unsafe(no_mangle)]
            pub unsafe extern "C" fn $export(input_len: i32) -> i32 {
                let Ok(input_len) = usize::try_from(input_len) else { return -1; };
                if input_len > CAPACITY { return -1; }
                // Safety: the Wasm host starts one fresh, import-free instance per call.
                // The SDK is only used on single-threaded wasm32-unknown-unknown guests.
                // No reference to this static may escape a handler invocation.
                let bytes = unsafe { &mut *core::ptr::addr_of_mut!(NCP_BYTES) };
                if core::str::from_utf8(&bytes[..input_len]).is_err() { return -1; }
                match $handler(bytes, input_len) {
                    Some(n) if n <= CAPACITY => n as i32,
                    _ => -1,
                }
            }
        )+
    };
}
