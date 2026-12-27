//! A nested value has one nominal type but may occupy several adjacent
//! cells. Resolve forward references before lowering any constructor.
use super::*;

pub(super) fn resolve(catalog: &mut Catalog, first: usize) -> Checked<()> {
    let mut active = HashSet::new();
    for id in first..catalog.layouts.len() {
        width(catalog, id, &mut active)?;
    }
    Ok(())
}

fn width(catalog: &mut Catalog, id: usize, active: &mut HashSet<usize>) -> Checked<usize> {
    let layout = &catalog.layouts[id];
    if layout.width > 0 {
        return Ok(layout.width);
    }
    let at = layout.at;
    if !active.insert(id) {
        return Err(at.error(format!("recursive layout for {}", layout.name)));
    }
    if active.len() > 64 {
        return Err(at.error("nested layout depth limit exceeded"));
    }
    let variants = layout.variants;
    let public = layout.public;
    let owned = layout.owns_storage();
    let members = layout.members.clone();
    let mut cells = usize::from(variants);
    for (_, ty) in members {
        let n = match ty {
            Some(Type::Data(child)) => {
                let inner = &catalog.layouts[child];
                if inner.owns_storage() || owned {
                    return Err(at.error("owning records cannot be nested"));
                }
                if public && !inner.public {
                    return Err(at.error("public layout exposes a private type"));
                }
                width(catalog, child, active)?
            }
            Some(Type::Bool | Type::I32 | Type::Buffer) => 1,
            None => 0,
            _ => return Err(at.error("inline fields require i32, bool or a copyable data type")),
        };
        cells = if variants {
            cells.max(1 + n)
        } else {
            cells + n
        };
        if cells > 4 {
            return Err(at.error("nested layout exceeds four inline cells"));
        }
    }
    active.remove(&id);
    catalog.layouts[id].width = cells;
    Ok(cells)
}
