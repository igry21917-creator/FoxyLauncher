use super::{folder, regular_file, Dimensions, Metadata};
use crate::Store;
use anyhow::{ensure, Context, Result};
use fastnbt::{ByteArray, LongArray};
use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs::File, io::Read, path::Path};
use tauri::State;

#[derive(Serialize)]
pub(crate) struct Materials {
    name: String,
    dimensions: [u64; 3],
    total_blocks: u64,
    total_shulkers: u64,
    materials: Vec<Material>,
    preview: Preview,
}

#[derive(Serialize)]
struct Material {
    block_id: String,
    name: String,
    count: u64,
    shulkers: u64,
    stacks: u64,
    remainder: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Root {
    regions: Option<std::collections::BTreeMap<String, Region>>,
    metadata: Option<Metadata>,
    schematic: Option<Sponge>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Region {
    position: Option<Dimensions>,
    size: Dimensions,
    block_state_palette: Vec<StateName>,
    block_states: LongArray,
}

#[derive(Deserialize, Serialize, Default)]
struct StateName {
    #[serde(rename(deserialize = "Name"))]
    name: String,
    #[serde(default, rename(deserialize = "Properties"))]
    properties: HashMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Sponge {
    width: u16,
    height: u16,
    length: u16,
    metadata: Option<Metadata>,
    palette: Option<HashMap<String, usize>>,
    block_data: Option<ByteArray>,
    blocks: Option<SpongeBlocks>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct SpongeBlocks {
    palette: HashMap<String, usize>,
    data: ByteArray,
}

type Counts = HashMap<String, u64>;

#[derive(Serialize)]
struct Preview {
    size: [u64; 3],
    step: u64,
    palette: Vec<StateName>,
    cells: Vec<u32>,
}

impl Preview {
    fn new(dimensions: [u64; 3]) -> Self {
        let mut step = dimensions
            .into_iter()
            .max()
            .unwrap_or(1)
            .div_ceil(512)
            .max(1);
        let mut size = dimensions.map(|v| v.div_ceil(step));
        while size.iter().product::<u64>() > 250_000 {
            step *= 2;
            size = dimensions.map(|v| v.div_ceil(step));
        }
        Self {
            size,
            step,
            palette: vec![StateName::default()],
            cells: vec![0; size.iter().product::<u64>() as usize],
        }
    }

    fn register(&mut self, state: StateName) -> u32 {
        if matches!(
            state.name.as_str(),
            "minecraft:air" | "minecraft:cave_air" | "minecraft:void_air"
        ) {
            return 0;
        }
        self.palette.push(state);
        (self.palette.len() - 1) as u32
    }

    fn put(&mut self, i: u64, [w, _, d]: [u64; 3], offset: [u64; 3], id: u32) {
        if id == 0 {
            return;
        }
        let x = (i % w + offset[0]) / self.step;
        let y = (i / w / d + offset[1]) / self.step;
        let z = (i / w % d + offset[2]) / self.step;
        self.cells[(x + self.size[0] * (z + self.size[2] * y)) as usize] = id;
    }

    fn add(&self, counts: &mut Counts, id: u32, n: u64) {
        if id != 0 && n > 0 {
            *counts
                .entry(self.palette[id as usize].name.clone())
                .or_default() += n;
        }
    }
}

fn volume(size: [u64; 3]) -> Result<u64> {
    let [x, y, z] = size;
    x.checked_mul(y)
        .and_then(|v| v.checked_mul(z))
        .filter(|v| *v > 0)
        .context("Invalid dimensions")
}

fn litematic(
    regions: std::collections::BTreeMap<String, Region>,
    counts: &mut Counts,
) -> Result<([u64; 3], Preview)> {
    ensure!(!regions.is_empty(), "Missing regions");
    let mut min = [i64::MAX; 3];
    let mut max = [i64::MIN; 3];
    let mut parts = Vec::new();
    for region in regions.into_values() {
        let mut origin = [0; 3];
        let pos = region.position.unwrap_or(Dimensions { x: 0, y: 0, z: 0 });
        let size = region.size;
        let lengths = [size.x, size.y, size.z].map(i64::from);
        for (axis, start) in [pos.x, pos.y, pos.z].map(i64::from).into_iter().enumerate() {
            let end = start + lengths[axis] - lengths[axis].signum();
            origin[axis] = start.min(end);
            min[axis] = min[axis].min(origin[axis]);
            max[axis] = max[axis].max(start.max(end));
        }
        parts.push((
            origin,
            lengths.map(i64::unsigned_abs),
            region.block_state_palette,
            region.block_states,
        ));
    }
    let dimensions = std::array::from_fn(|i| (max[i] - min[i] + 1) as u64);
    let mut preview = Preview::new(dimensions);
    for (origin, size, palette, words) in parts {
        let offset = std::array::from_fn(|i| (origin[i] - min[i]) as u64);
        let n = volume(size)?;

        ensure!(!palette.is_empty(), "Empty palette");
        let bits = (usize::BITS - (palette.len() - 1).leading_zeros()).max(2) as u64;

        ensure!(n <= words.len() as u64 * 64 / bits, "Truncated BlockStates");
        let mask = (1u64 << bits) - 1;
        let mut histogram: Vec<_> = palette
            .into_iter()
            .map(|entry| (preview.register(entry), 0u64))
            .collect();
        // Litematica packs entries continuously, including across word boundaries.
        for i in 0..n {
            let bit = i * bits;
            let word = (bit / 64) as usize;
            let shift = bit % 64;
            let mut value = (words[word] as u64) >> shift;
            if shift + bits > 64 {
                value |= (words[word + 1] as u64) << (64 - shift);
            }
            let (id, count) = histogram
                .get_mut((value & mask) as usize)
                .context("Invalid palette index")?;
            *count += 1;
            preview.put(i, size, offset, *id);
        }
        for (id, count) in histogram {
            preview.add(counts, id, count);
        }
    }
    Ok((dimensions, preview))
}

fn sponge(doc: Sponge, counts: &mut Counts) -> Result<([u64; 3], Preview)> {
    let size = [doc.width, doc.height, doc.length].map(u64::from);
    let n = volume(size)?;
    let SpongeBlocks { palette, data } = match doc.blocks {
        Some(blocks) => blocks,
        None => SpongeBlocks {
            palette: doc.palette.context("Missing palette")?,
            data: doc.block_data.context("Missing BlockData")?,
        },
    };
    ensure!(n <= data.len() as u64, "Truncated BlockData");
    let mut preview = Preview::new(size);
    let mut histogram = HashMap::new();
    for (state, index) in palette {
        let (name, props) = state.split_once('[').unwrap_or((&state, ""));
        let properties = props
            .trim_end_matches(']')
            .split(',')
            .filter_map(|pair| pair.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        let id = preview.register(StateName {
            name: name.to_owned(),
            properties,
        });
        ensure!(
            histogram.insert(index, (id, 0u64)).is_none(),
            "Duplicate palette index"
        );
    }
    let mut bytes = data.iter();
    for i in 0..n {
        let mut index = 0usize;
        let mut shift = 0;
        loop {
            let b = *bytes.next().context("Truncated VarInt")? as u8;
            ensure!(shift < 28 || b < 8, "Invalid VarInt");
            index |= usize::from(b & 127) << shift;
            if b < 128 {
                break;
            }
            shift += 7;
        }
        let (id, count) = histogram.get_mut(&index).context("Invalid palette index")?;
        *count += 1;
        preview.put(i, size, [0; 3], *id);
    }
    ensure!(bytes.next().is_none(), "Excess BlockData");
    for (state, count) in histogram.into_values() {
        preview.add(counts, state, count);
    }
    Ok((size, preview))
}

pub(super) fn read(path: &Path, input: impl Read) -> Result<Materials> {
    const LIMIT: u64 = 128 * 1024 * 1024;
    let mut bytes = Vec::new();
    let mut input = std::io::BufReader::new(input);
    if std::io::BufRead::fill_buf(&mut input)?.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(input)
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)?;
    } else {
        input.take(LIMIT + 1).read_to_end(&mut bytes)?;
    }
    ensure!(bytes.len() as u64 <= LIMIT, "Schematic exceeds 128 MiB");
    let root: Root = fastnbt::from_bytes(&bytes)?;
    let mut counts = Counts::new();
    let ((dimensions, preview), metadata) = if let Some(regions) = root.regions {
        (litematic(regions, &mut counts)?, root.metadata)
    } else {
        let mut doc = match root.schematic {
            Some(doc) => doc,
            None => fastnbt::from_bytes(&bytes)?,
        };
        let metadata = doc.metadata.take();
        (sponge(doc, &mut counts)?, metadata)
    };
    let name = metadata
        .and_then(|m| m.name)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let total_blocks: u64 = counts.values().sum();
    let mut materials = Vec::with_capacity(counts.len());
    for (block_id, count) in counts {
        let name = block_id
            .rsplit(':')
            .next()
            .unwrap_or_default()
            .split('_')
            .filter_map(|word| {
                let mut chars = word.chars();
                Some(format!(
                    "{}{}",
                    chars.next()?.to_ascii_uppercase(),
                    chars.as_str()
                ))
            })
            .collect::<Vec<_>>()
            .join(" ");
        materials.push(Material {
            block_id,
            name,
            count,
            shulkers: count / 1728,
            stacks: count % 1728 / 64,
            remainder: count % 64,
        });
    }
    materials.sort_unstable_by(|a, b| b.count.cmp(&a.count).then(a.block_id.cmp(&b.block_id)));
    Ok(Materials {
        name,
        dimensions,
        total_blocks,
        total_shulkers: total_blocks.div_ceil(1728),
        materials,
        preview,
    })
}

#[tauri::command]
pub(crate) async fn get_schematic_materials(
    store: State<'_, Store>,
    instance_id: String,
    filename: String,
) -> crate::Result<Materials> {
    let root = store.minecraft.clone();
    tokio::task::spawn_blocking(move || {
        let path = folder(&root, &instance_id)?.join(super::filename(&filename)?);
        regular_file(&path)?;
        read(&path, File::open(&path)?)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use fastnbt::{nbt, Value};
    use flate2::{write::GzEncoder, Compression};
    use std::io::Write;

    fn parse(value: Value) -> Result<Materials> {
        let file = tempfile::NamedTempFile::new()?;
        let mut writer = GzEncoder::new(file.as_file(), Compression::fast());
        writer.write_all(&fastnbt::to_bytes(&value)?)?;
        writer.finish()?;
        read(file.path(), File::open(file.path())?)
    }

    #[test]
    fn regions_cross_word_and_ignore_air() -> Result<()> {
        // Entry 21 starts at bit 63. Index 3 uses both words.
        let doc = nbt!({"Metadata":{"Name":"Bridge","TotalBlocks":9999},"Regions":{
            "a":{"Size":{"x":-22,"y":1,"z":1},
                "BlockStatePalette":[{"Name":"minecraft:air"},{"Name":"minecraft:void_air"},{"Name":"minecraft:cave_air"},{"Name":"minecraft:stone_bricks"},{"Name":"minecraft:dirt"}],
                "BlockStates":LongArray::new(vec![i64::MIN | 17,1])},
            "b":{"Position":{"x":1,"y":0,"z":0},"Size":{"x":2,"y":1,"z":1},
                "BlockStatePalette":[{"Name":"minecraft:stone_bricks"},{"Name":"minecraft:oak_trapdoor","Properties":{"open":"true","facing":"west"}}],
                "BlockStates":LongArray::new(vec![4])}
        }});
        let result = parse(doc)?;
        assert_eq!(result.name, "Bridge");
        assert_eq!(result.dimensions, [24, 1, 1]);
        assert_eq!(result.total_blocks, 3);
        let p = result.preview;
        assert_eq!(p.size, [24, 1, 1]);
        assert_eq!(
            p.palette[p.cells[21] as usize].name,
            "minecraft:stone_bricks"
        );
        let trapdoor = &p.palette[p.cells[23] as usize];
        assert_eq!(trapdoor.name, "minecraft:oak_trapdoor");
        assert_eq!(trapdoor.properties["facing"], "west");
        assert_eq!(trapdoor.properties["open"], "true");
        assert_eq!(p.cells[0], 0);
        assert_eq!(result.materials.len(), 2);
        assert_eq!(result.materials[0].name, "Stone Bricks");
        assert_eq!(result.materials[0].count, 2);
        Ok(())
    }

    #[test]
    fn sponge_versions_and_varints() -> Result<()> {
        let result = parse(nbt!({"Width":1800i16,"Height":1i16,"Length":1i16,
            "Palette":{"minecraft:oak_log[axis=x]":0,"minecraft:oak_log[axis=y]":1},
            "BlockData":ByteArray::new((0..1800).map(|i| (i%2) as i8).collect())
        }))?;
        let row = &result.materials[0];
        assert_eq!(result.preview.palette.len(), 3);
        assert_ne!(
            result.preview.palette[1].properties["axis"],
            result.preview.palette[2].properties["axis"]
        );
        assert_eq!(result.total_shulkers, 2);
        assert_eq!(
            (row.count, row.shulkers, row.stacks, row.remainder),
            (1800, 1, 1, 8)
        );
        let wrapped = |data| {
            nbt!({"Schematic":{"Width":1i16,"Height":1i16,"Length":1i16,
            "Blocks":{"Palette":{"minecraft:stone":128},"Data":ByteArray::new(data)}}})
        };
        assert_eq!(parse(wrapped(vec![-128, 1]))?.total_blocks, 1);
        assert!(parse(wrapped(vec![-128])).is_err());
        assert!(parse(wrapped(vec![2])).is_err());
        Ok(())
    }
}
