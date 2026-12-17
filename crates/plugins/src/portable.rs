//! Import-free command modules with a fresh, fuel- and memory-limited instance per invocation.
use super::{error, PluginError};
use crate::commands::{MAX_COMMAND_INPUT, MAX_COMMAND_OUTPUT};
use wasmi::{
    Config, EnforcedLimits, Engine, Instance, Linker, Memory, Module, Store, StoreLimits,
    StoreLimitsBuilder,
};

const MAX_CODE: usize = 64 * 1024;
const MAX_MEMORY: usize = 2 * 1024 * 1024;
const FUEL: u64 = 8_000_000;

#[derive(Debug)]
pub(super) struct Portable {
    engine: Engine,
    module: Module,
}
impl Portable {
    pub fn new<'a>(hex: &str, exports: impl Iterator<Item = &'a str>) -> Result<Self, PluginError> {
        if hex.len() > MAX_CODE * 2 || !hex.len().is_multiple_of(2) || !hex.is_ascii() {
            return Err(error("invalid Wasm hex or module exceeds 64 KiB"));
        }
        let bytes: Vec<u8> = hex
            .as_bytes()
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| {
                let a = (pair[0] as char).to_digit(16)?;
                let b = (pair[1] as char).to_digit(16)?;
                Some((a * 16 + b) as u8)
            })
            .collect::<Option<_>>()
            .ok_or_else(|| error("invalid Wasm hex"))?;
        if !bytes.starts_with(b"\0asm\x01\0\0\0") {
            return Err(error("expected binary WebAssembly version 1"));
        }
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .enforced_limits(EnforcedLimits::strict());
        let engine = Engine::new(&config);
        let module = Module::new(&engine, &bytes[..])
            .map_err(|_| error("invalid or unsupported Wasm module"))?;
        if module.imports().next().is_some() {
            return Err(error("Wasm imports are forbidden"));
        }
        let result = Self { engine, module };
        let (store, instance, _) = result.instance()?;
        for name in ["ncp_buffer", "ncp_capacity"] {
            instance
                .get_typed_func::<(), i32>(&store, name)
                .map_err(|_| error(format!("missing or invalid {name} export")))?;
        }
        for name in exports {
            if name.is_empty()
                || name.len() > 64
                || name.starts_with("ncp_")
                || !name.bytes().all(|x| x.is_ascii_alphanumeric() || x == b'_')
            {
                return Err(error("invalid Wasm command export name"));
            }
            instance
                .get_typed_func::<i32, i32>(&store, name)
                .map_err(|_| error(format!("missing or invalid {name} export")))?;
        }
        Ok(result)
    }
    fn instance(&self) -> Result<(Store<StoreLimits>, Instance, Memory), PluginError> {
        let mut store = Store::new(
            &self.engine,
            StoreLimitsBuilder::new()
                .memory_size(MAX_MEMORY)
                .table_elements(1024)
                .instances(1)
                .memories(1)
                .tables(1)
                .build(),
        );
        store.limiter(|s| s);
        store
            .set_fuel(FUEL)
            .map_err(|_| error("failed to configure Wasm fuel"))?;
        let instance = Linker::<StoreLimits>::new(&self.engine)
            .instantiate(&mut store, &self.module)
            .and_then(|p| p.ensure_no_start(&mut store).map_err(Into::into))
            .map_err(|_| error("Wasm uses a start function or exceeds instance limits"))?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| error("missing exported memory"))?;
        Ok((store, instance, memory))
    }
    pub fn run(&self, export: &str, text: &str) -> Result<String, PluginError> {
        if text.len() > MAX_COMMAND_INPUT {
            return Err(error("command selection exceeds 256 KiB"));
        }
        let (mut store, instance, memory) = self.instance()?;
        let lookup = |name| {
            instance
                .get_typed_func::<(), i32>(&store, name)
                .map_err(|_| error("invalid Wasm buffer ABI"))
        };
        let buffer = lookup("ncp_buffer")?;
        let capacity = lookup("ncp_capacity")?;
        let failed = |_| error("Wasm command trapped or exhausted its fuel");
        let start = usize::try_from(buffer.call(&mut store, ()).map_err(failed)?)
            .map_err(|_| error("invalid Wasm buffer address"))?;
        let cap = usize::try_from(capacity.call(&mut store, ()).map_err(failed)?)
            .map_err(|_| error("invalid Wasm buffer capacity"))?;
        if cap < text.len()
            || cap > MAX_COMMAND_OUTPUT
            || start
                .checked_add(cap)
                .is_none_or(|end| end > memory.data(&store).len())
        {
            return Err(error(
                "invalid Wasm buffer or selection too large for plugin",
            ));
        }
        memory
            .write(&mut store, start, text.as_bytes())
            .map_err(|_| error("failed to copy selection into Wasm"))?;
        let command = instance
            .get_typed_func::<i32, i32>(&store, export)
            .map_err(|_| error("invalid command signature"))?;
        let n = usize::try_from(
            command
                .call(&mut store, text.len() as i32)
                .map_err(failed)?,
        )
        .map_err(|_| error("Wasm command declined the selection"))?;
        if n > cap {
            return Err(error("Wasm command returned too many bytes"));
        }
        String::from_utf8(memory.data(&store)[start..start + n].to_vec())
            .map_err(|_| error("Wasm result is not UTF-8"))
    }
}
