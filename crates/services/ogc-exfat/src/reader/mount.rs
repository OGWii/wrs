//! Mount the volume only after its required root metadata has passed validation.

use alloc::{vec, vec::Vec};

use crate::Error;

use super::{
    directory::{Entry, Record, new_file_set, next_record, scan_record, valid_name},
    metadata::{MAX_UPCASE_BYTES, Upcase, check_bits},
    partition::{Mode, locate},
    stream::{Cursor, Data, Stream, WriteSector},
};

pub(crate) struct Mounted<R, W = WriteSector> {
    pub(crate) data: Data<R, W>,
    pub(crate) root: Stream,
    pub(crate) upcase: Upcase,
    bitmap: Stream,
    upcase_stream: Stream,
    allocation_hint: u32,
    pub(crate) write_blocked: bool,
}

impl<R: FnMut(u64, &mut [u8]) -> Result<(), Error>> Mounted<R, WriteSector> {
    pub(crate) fn open(sectors: u64, sector_size: usize, read: R) -> Result<Self, Error> {
        Self::open_read(sectors, sector_size, read, false)
    }

    pub(crate) fn open_read(
        sectors: u64,
        sector_size: usize,
        mut read: R,
        recovery: bool,
    ) -> Result<Self, Error> {
        if !matches!(sector_size, 512 | 1024 | 2048 | 4096) {
            return Err(Error::Unsupported);
        }
        let mut scratch = vec![0; sector_size];
        let (base, geometry) = locate(
            sectors,
            &mut scratch,
            &mut read,
            if recovery { Mode::Recover } else { Mode::Read },
        )?;
        let data = Data::new(base, geometry, sector_size, read);
        Self::finish_open(data, geometry)
    }
}

impl<R, W> Mounted<R, W>
where
    R: FnMut(u64, &mut [u8]) -> Result<(), Error>,
    W: FnMut(u64, &[u8]) -> Result<(), Error>,
{
    pub(crate) fn open_writable(
        sectors: u64,
        sector_size: usize,
        mut read: R,
        write: W,
    ) -> Result<Self, Error> {
        if !matches!(sector_size, 512 | 1024 | 2048 | 4096) {
            return Err(Error::Unsupported);
        }
        let mut scratch = vec![0; sector_size];
        let (base, geometry) = locate(sectors, &mut scratch, &mut read, Mode::Write)?;
        let mut data = Data::new_writable(base, geometry, sector_size, read, write);
        // The backup boot sector contains stale volume flags.
        let mut flags = [0; 2];
        data.read_raw(0, 106, &mut flags)?;
        if u16::from_le_bytes(flags) & 2 != 0 {
            return Err(Error::Dirty);
        }
        if u16::from_le_bytes(flags) & 4 != 0 {
            return Err(Error::ReadOnly);
        }
        Self::finish_open(data, geometry)
    }

    fn finish_open(mut data: Data<R, W>, geometry: super::boot::Geometry) -> Result<Self, Error> {
        let root = data.root_stream(geometry.root_cluster)?;
        let mut bitmap = None;
        let mut upcase = None;
        let mut directory = Directory::new(root);
        while let Some(record) = directory.next(&mut data)? {
            match record {
                Record::Bitmap(stream) if bitmap.is_none() => bitmap = Some(stream),
                Record::Upcase(stream, checksum) if upcase.is_none() => {
                    upcase = Some((stream, checksum));
                }
                Record::File(_) => {}
                _ => return Err(Error::Corrupt),
            }
        }
        let bitmap = bitmap.ok_or(Error::Corrupt)?;
        let (upcase, checksum) = upcase.ok_or(Error::Corrupt)?;
        if bitmap.length < u64::from(geometry.cluster_count).div_ceil(8)
            || upcase.length == 0
            || upcase.length > MAX_UPCASE_BYTES
        {
            return Err(Error::Corrupt);
        }
        // Verify the bitmap's chain before using the bitmap to check allocation.
        data.validate(bitmap, |_, _, _| Ok(()))?;
        for stream in [root, bitmap, upcase] {
            validate_allocated(&mut data, bitmap, stream)?;
        }
        let mut bytes = vec![0; upcase.length as usize];
        let size = data.read(upcase, &mut Cursor::default(), 0, &mut bytes)?;
        if size != bytes.len() {
            return Err(Error::Corrupt);
        }
        let upcase_stream = upcase;
        let upcase = Upcase::parse(&bytes, checksum)?;
        Ok(Self {
            data,
            root,
            upcase,
            bitmap,
            upcase_stream,
            allocation_hint: 2,
            write_blocked: false,
        })
    }

    /// Resolve components relative to the volume root. Every matched stream is checked.
    pub(crate) fn lookup(&mut self, path: &str) -> Result<Entry, Error> {
        let mut entry = Entry {
            attributes: 0x10,
            name: vec![u16::from(b'/')],
            name_hash: 0,
            stream: self.root,
            parent: self.root,
            entry_offset: 0,
            secondary_count: 0,
        };
        let mut at_root = true;
        for component in path.split('/').filter(|part| !part.is_empty()) {
            if !entry.directory() {
                return Err(Error::NotDirectory);
            }
            let mut name = [0u16; 255];
            let mut len = 0;
            for unit in component.encode_utf16() {
                *name.get_mut(len).ok_or(Error::InvalidPath)? = unit;
                len += 1;
            }
            let name = &name[..len];
            if !valid_name(name) {
                return Err(Error::InvalidPath);
            }
            let hash = self.upcase.hash(name.iter().copied());
            let mut walk = Directory::new(entry.stream);
            entry = loop {
                let candidate = self.next_file(&mut walk, at_root)?.ok_or(Error::NotFound)?;
                if candidate.name_hash == hash && self.upcase.matches(&candidate.name, name) {
                    break candidate;
                }
            };
            self.validate(entry.stream)?;
            at_root = false;
        }
        if path.ends_with('/') && !entry.directory() {
            return Err(Error::NotDirectory);
        }
        Ok(entry)
    }

    pub(crate) fn next_file(
        &mut self,
        walk: &mut Directory,
        at_root: bool,
    ) -> Result<Option<Entry>, Error> {
        self.next_file_with_policy(walk, at_root, false)
    }

    fn next_file_with_policy(
        &mut self,
        walk: &mut Directory,
        at_root: bool,
        removing: bool,
    ) -> Result<Option<Entry>, Error> {
        while let Some(record) =
            walk.next_with_policy(&mut self.data, removing, at_root, Some(&self.upcase))?
        {
            if let Record::File(entry) = record {
                return Ok(Some(entry));
            }
        }
        Ok(None)
    }

    pub(crate) fn validate(&mut self, stream: Stream) -> Result<(), Error> {
        validate_allocated(&mut self.data, self.bitmap, stream)
    }

    pub(crate) fn update_entry(&mut self, entry: &Entry, stream: Stream) -> Result<(), Error> {
        let size = (usize::from(entry.secondary_count) + 1) * 32;
        let mut record = vec![0; size];
        if self.data.read(
            entry.parent,
            &mut Cursor::default(),
            entry.entry_offset,
            &mut record,
        )? != size
        {
            return Err(Error::Corrupt);
        }
        super::directory::update_file_set(&mut record, stream)?;
        if self.data.write(
            entry.parent,
            &mut Cursor::default(),
            entry.entry_offset,
            &record,
        )? != size
        {
            return Err(Error::Io);
        }
        Ok(())
    }

    pub(crate) fn refresh_entry(&mut self, entry: &mut Entry) -> Result<(), Error> {
        let size = (usize::from(entry.secondary_count) + 1) * 32;
        let mut bytes = vec![0; size];
        if self.data.read(
            entry.parent,
            &mut Cursor::default(),
            entry.entry_offset,
            &mut bytes,
        )? != size
        {
            return Err(Error::Corrupt);
        }
        let mut slots = bytes.as_chunks::<32>().0.iter().copied();
        let Some(Record::File(current)) = next_record(&mut || Ok(slots.next()))? else {
            return Err(Error::InvalidHandle);
        };
        if current.name != entry.name || current.name_hash != entry.name_hash {
            return Err(Error::InvalidHandle);
        }
        self.validate(current.stream)?;
        entry.stream = current.stream;
        entry.attributes = current.attributes;
        Ok(())
    }

    // Reject unsupported mutations before latching the dirty barrier.
    // Once a real write starts, failures must still leave the barrier set.
    fn require_writable(&self) -> Result<(), Error> {
        if !self.data.is_writable() {
            return Err(Error::ReadOnly);
        }
        if self.write_blocked {
            return Err(Error::Dirty);
        }
        Ok(())
    }

    pub(crate) fn create_file(&mut self, path: &str) -> Result<Entry, Error> {
        if path.ends_with('/') || path.is_empty() {
            return Err(Error::InvalidPath);
        }
        match self.lookup(path) {
            Ok(_) => return Err(Error::AlreadyExists),
            Err(Error::NotFound) => {}
            Err(error) => return Err(error),
        }
        let (parent_path, leaf) = path.rsplit_once('/').unwrap_or(("", path));
        let parent_path = if parent_path.is_empty() {
            "/"
        } else {
            parent_path
        };
        let parent = self.lookup(parent_path)?;
        if !parent.directory() {
            return Err(Error::NotDirectory);
        }
        let name: Vec<u16> = leaf.encode_utf16().collect();
        if !valid_name(&name) || name.len() > 255 {
            return Err(Error::InvalidPath);
        }
        let name_hash = self.upcase.hash(name.iter().copied());
        let mut record = new_file_set(&name, name_hash)?;
        super::directory::update_file_set(&mut record, Stream::new(0, 0, 0, false))?;
        let offset = self.find_end_slot(parent.stream, record.len())?;
        self.require_writable()?;
        self.set_volume_dirty(true)?;
        if self
            .data
            .write(parent.stream, &mut Cursor::default(), offset, &record)?
            != record.len()
        {
            return Err(Error::Io);
        }
        let end_offset = offset + record.len() as u64;
        if self
            .data
            .write(parent.stream, &mut Cursor::default(), end_offset, &[0; 32])?
            != 32
        {
            return Err(Error::Io);
        }
        self.set_volume_dirty(false)?;
        Ok(Entry {
            attributes: 0x20,
            name,
            name_hash,
            stream: Stream::new(0, 0, 0, false),
            parent: parent.stream,
            entry_offset: offset,
            secondary_count: record[1],
        })
    }

    fn find_end_slot(&mut self, directory: Stream, entry_set_bytes: usize) -> Result<u64, Error> {
        let required = entry_set_bytes.checked_add(32).ok_or(Error::NoSpace)? as u64;
        let mut offset = 0u64;
        let mut slot = [0; 32];
        while offset
            .checked_add(required)
            .is_some_and(|end| end <= directory.length)
        {
            if self
                .data
                .read(directory, &mut Cursor::default(), offset, &mut slot)?
                != slot.len()
            {
                return Err(Error::Corrupt);
            }
            if slot[0] == 0 {
                return Ok(offset);
            }
            offset += 32;
        }
        Err(Error::NoSpace)
    }

    pub(crate) fn write_file(
        &mut self,
        entry: &mut Entry,
        cursor: &mut Cursor,
        offset: u64,
        input: &[u8],
    ) -> Result<usize, Error> {
        if input.is_empty() {
            return Ok(0);
        }
        self.require_writable()?;
        let end = offset
            .checked_add(input.len() as u64)
            .ok_or(Error::NoSpace)?;
        self.refresh_entry(entry)?;
        if entry.readonly() {
            return Err(Error::ReadOnly);
        }
        let old = entry.stream;
        let length = old.length.max(end);
        let cluster_bytes =
            u64::from(self.data.geometry().sectors_per_cluster) * self.data.sector_size() as u64;
        let required = length.div_ceil(cluster_bytes);
        self.check_free_clusters(required - old.length.div_ceil(cluster_bytes))?;
        self.set_volume_dirty(true)?;
        let mut updated = self.ensure_capacity(old, required)?;
        updated.length = length;
        if offset > old.valid_length {
            let mut zero_offset = old.valid_length;
            let zeros = [0; 512];
            while zero_offset < offset {
                let count = (offset - zero_offset).min(zeros.len() as u64) as usize;
                self.data
                    .write(updated, cursor, zero_offset, &zeros[..count])?;
                zero_offset += count as u64;
            }
        }
        let written = self.data.write(updated, cursor, offset, input)?;
        if written != input.len() {
            return Err(Error::Io);
        }
        updated.valid_length = old.valid_length.max(end);
        if updated != old {
            self.update_entry(entry, updated)?;
            entry.stream = updated;
        }
        self.set_volume_dirty(false)?;
        Ok(written)
    }

    pub(crate) fn truncate_file(
        &mut self,
        entry: &mut Entry,
        new_length: u64,
    ) -> Result<(), Error> {
        self.refresh_entry(entry)?;
        if entry.readonly() {
            return Err(Error::ReadOnly);
        }
        let old = entry.stream;
        if new_length == old.length {
            return Ok(());
        }
        self.require_writable()?;
        let cluster_bytes =
            u64::from(self.data.geometry().sectors_per_cluster) * self.data.sector_size() as u64;
        let old_count = old.length.div_ceil(cluster_bytes);
        let new_count = new_length.div_ceil(cluster_bytes);
        self.check_free_clusters(new_count.saturating_sub(old_count))?;
        self.set_volume_dirty(true)?;
        let mut stream = if new_length > old.length {
            let mut stream = self.ensure_capacity(old, new_count)?;
            stream.length = new_length;
            let mut offset = old.valid_length;
            let zeros = [0; 512];
            while offset < new_length {
                let count = (new_length - offset).min(zeros.len() as u64) as usize;
                self.data
                    .write(stream, &mut Cursor::default(), offset, &zeros[..count])?;
                offset += count as u64;
            }
            stream.valid_length = new_length;
            stream
        } else {
            if new_length == 0 {
                Stream::new(0, 0, 0, false)
            } else {
                Stream::new(
                    old.first_cluster,
                    new_length,
                    old.valid_length.min(new_length),
                    old.contiguous,
                )
            }
        };
        if new_length != 0 {
            stream.valid_length = stream.valid_length.min(new_length);
        }
        // Publish the shortened file before releasing anything its old entry
        // referenced. An interrupted operation may leak space, not publish a
        // live directory entry that already points at free clusters.
        self.update_entry(entry, stream)?;
        entry.stream = stream;
        if new_count < old_count {
            self.release_clusters(old, new_count, old_count)?;
        }
        self.set_volume_dirty(false)?;
        Ok(())
    }

    /// Remove a directory tree only after validating all live allocations.
    /// Publish inactive directory records before releasing their clusters.
    pub(crate) fn remove_directory_tree(&mut self, path: &str) -> Result<(), Error> {
        const MAX_ENTRIES: usize = 16_384;
        const MAX_RANGES: usize = 65_536;
        const MAX_DEPTH: usize = 64;
        self.require_writable()?;
        let target = self.lookup(path)?;
        if target.secondary_count == 0 {
            return Err(Error::InvalidPath);
        }
        if !target.directory() {
            return Err(Error::NotDirectory);
        }
        let cluster_bytes =
            u64::from(self.data.geometry().sectors_per_cluster) * self.data.sector_size() as u64;
        let mut ranges = Vec::new();
        let mut collect_range = |first, count| -> Result<(), Error> {
            if ranges.len() == MAX_RANGES {
                return Err(Error::Unsupported);
            }
            ranges.try_reserve(1).map_err(|_| Error::NoSpace)?;
            ranges.push((u64::from(first), u64::from(first) + u64::from(count)));
            Ok(())
        };
        for stream in [self.root, self.bitmap, self.upcase_stream] {
            validate_allocated_with(&mut self.data, self.bitmap, stream, &mut collect_range)?;
        }

        let mut seen = 0;
        let mut plan = Vec::new();
        let mut walk = vec![(Directory::new(self.root), false)];
        while !walk.is_empty() {
            let at_root = walk.len() == 1;
            let (directory, inside) = walk.last_mut().ok_or(Error::Corrupt)?;
            let Some(entry) = self.next_file_with_policy(directory, at_root, true)? else {
                walk.pop();
                continue;
            };
            seen += 1;
            if seen > MAX_ENTRIES {
                return Err(Error::Unsupported);
            }
            // Benign vendor secondaries can own their own allocations.
            // Their layout must not be modified by this writer.
            if usize::from(entry.secondary_count) != 1 + entry.name.len().div_ceil(15) {
                return Err(Error::Unsupported);
            }
            validate_allocated_with(
                &mut self.data,
                self.bitmap,
                entry.stream,
                &mut collect_range,
            )?;
            let remove = *inside
                || (entry.parent == target.parent && entry.entry_offset == target.entry_offset);
            if remove {
                if entry.readonly() {
                    return Err(Error::ReadOnly);
                }
                plan.try_reserve(1).map_err(|_| Error::NoSpace)?;
                plan.push((
                    entry.parent,
                    entry.entry_offset,
                    entry.secondary_count,
                    entry.stream,
                ));
            }
            if entry.directory() {
                if entry.stream.length == 0 || !entry.stream.length.is_multiple_of(cluster_bytes) {
                    return Err(Error::Corrupt);
                }
                if walk.len() > MAX_DEPTH {
                    return Err(Error::Unsupported);
                }
                walk.try_reserve(1).map_err(|_| Error::NoSpace)?;
                walk.push((Directory::new(entry.stream), remove));
            }
        }
        if plan.is_empty() {
            return Err(Error::NotFound);
        }
        ranges.sort_unstable();
        if ranges.windows(2).any(|r| r[0].1 > r[1].0) {
            return Err(Error::Corrupt);
        }

        self.set_volume_dirty(true)?;
        for (parent, offset, secondaries, stream) in plan.into_iter().rev() {
            // Maximum supported set: one primary, one stream and 17 names.
            let mut bytes = [0; 19 * 32];
            let size = (usize::from(secondaries) + 1) * 32;
            let record = bytes.get_mut(..size).ok_or(Error::Corrupt)?;
            let mut cursor = Cursor::default();
            if self.data.read(parent, &mut cursor, offset, record)? != size
                || record[0] != 0x85
                || record[1] != secondaries
            {
                return Err(Error::Corrupt);
            }
            for slot in record.as_chunks_mut::<32>().0 {
                slot[0] &= 0x7f;
            }
            if self.data.write(parent, &mut cursor, offset, record)? != size {
                return Err(Error::Io);
            }
            let count = stream.length.div_ceil(cluster_bytes);
            if count != 0 {
                self.release_clusters(stream, 0, count)?;
            }
        }
        self.set_volume_dirty(false)?;
        Ok(())
    }

    fn release_clusters(
        &mut self,
        stream: Stream,
        keep_count: u64,
        old_count: u64,
    ) -> Result<(), Error> {
        if stream.contiguous {
            let first_free = u64::from(stream.first_cluster)
                .checked_add(keep_count)
                .ok_or(Error::Corrupt)?;
            let end = u64::from(stream.first_cluster)
                .checked_add(old_count)
                .ok_or(Error::Corrupt)?;
            for cluster in first_free..end {
                self.set_allocated(u32::try_from(cluster).map_err(|_| Error::Corrupt)?, false)?;
            }
            return Ok(());
        }
        let mut cluster = stream.first_cluster;
        if keep_count > 0 {
            for _ in 1..keep_count {
                cluster = self.data.next_cluster(cluster)?.ok_or(Error::Corrupt)?;
            }
            let first_free = self.data.next_cluster(cluster)?.ok_or(Error::Corrupt)?;
            self.data.set_fat_entry(cluster, u32::MAX)?;
            cluster = first_free;
        }
        for index in keep_count..old_count {
            let next = self.data.next_cluster(cluster)?;
            // Allocation is governed by the bitmap. Stale FAT for unallocated
            // clusters is ignored; only the retained chain needs its EOC changed.
            self.set_allocated(cluster, false)?;
            if let Some(next) = next {
                cluster = next;
            } else if index + 1 != old_count {
                return Err(Error::Corrupt);
            }
        }
        Ok(())
    }

    fn ensure_capacity(&mut self, stream: Stream, required: u64) -> Result<Stream, Error> {
        let cluster_bytes =
            u64::from(self.data.geometry().sectors_per_cluster) * self.data.sector_size() as u64;
        let current = stream.length.div_ceil(cluster_bytes);
        if required <= current {
            return Ok(stream);
        }
        let additional = required - current;
        if stream.contiguous && self.can_extend_contiguous(stream, current, additional)? {
            let start = if current == 0 {
                self.allocation_hint.max(2)
            } else {
                stream
                    .first_cluster
                    .checked_add(u32::try_from(current).map_err(|_| Error::NoSpace)?)
                    .ok_or(Error::NoSpace)?
            };
            let first = if current == 0 {
                start
            } else {
                stream.first_cluster
            };
            for cluster in start..start + u32::try_from(additional).map_err(|_| Error::NoSpace)? {
                self.set_allocated(cluster, true)?;
            }
            return Ok(Stream::new(first, stream.length, stream.valid_length, true));
        }

        let mut previous = if current == 0 {
            None
        } else if stream.contiguous {
            let last = stream
                .first_cluster
                .checked_add(u32::try_from(current - 1).map_err(|_| Error::Corrupt)?)
                .ok_or(Error::Corrupt)?;
            for cluster in stream.first_cluster..last {
                self.data.set_fat_entry(cluster, cluster + 1)?;
            }
            Some(last)
        } else {
            let mut cluster = stream.first_cluster;
            for _ in 1..current {
                cluster = self.data.next_cluster(cluster)?.ok_or(Error::Corrupt)?;
            }
            Some(cluster)
        };

        let mut first = stream.first_cluster;
        let count = self.data.geometry().cluster_count;
        let mut next = self.allocation_hint.clamp(2, count + 1);
        let mut remaining = count;
        let mut new_head = 0;
        // Make one cyclic pass. The cursor never revisits an uncommitted
        // reservation, so we need no RAM proportional to the new file size.
        for _ in 0..additional {
            let cluster = loop {
                if remaining == 0 {
                    return Err(Error::NoSpace);
                }
                let candidate = next;
                next = if next == count + 1 { 2 } else { next + 1 };
                remaining -= 1;
                if !self.is_allocated(candidate)? {
                    break candidate;
                }
            };
            if new_head == 0 {
                new_head = cluster;
            }
            self.data.set_fat_entry(cluster, u32::MAX)?;
            if let Some(last) = previous {
                self.data.set_fat_entry(last, cluster)?;
            } else {
                first = cluster;
            }
            previous = Some(cluster);
        }
        let mut cluster = new_head;
        let zero = alloc::vec![0; self.data.sector_size()];
        for index in 0..additional {
            self.set_allocated(cluster, true)?;
            let sector = self
                .data
                .geometry()
                .cluster_sector(cluster)
                .ok_or(Error::Corrupt)?;
            for offset in 0..self.data.geometry().sectors_per_cluster {
                self.data.write_raw(sector + u64::from(offset), 0, &zero)?;
            }
            if index + 1 < additional {
                cluster = self.data.next_cluster(cluster)?.ok_or(Error::Corrupt)?;
            }
        }
        self.allocation_hint = next;
        Ok(Stream::new(
            first,
            stream.length,
            stream.valid_length,
            false,
        ))
    }

    fn can_extend_contiguous(
        &mut self,
        stream: Stream,
        current: u64,
        additional: u64,
    ) -> Result<bool, Error> {
        let start = if current == 0 {
            self.allocation_hint
        } else {
            match stream
                .first_cluster
                .checked_add(u32::try_from(current).map_err(|_| Error::NoSpace)?)
            {
                Some(cluster) => cluster,
                None => return Ok(false),
            }
        };
        let end = u64::from(start) + additional;
        if end > u64::from(self.data.geometry().cluster_count) + 2 {
            return Ok(false);
        }
        for cluster in start..u32::try_from(end).map_err(|_| Error::NoSpace)? {
            if self.is_allocated(cluster)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn check_free_clusters(&mut self, mut needed: u64) -> Result<(), Error> {
        let count = u64::from(self.data.geometry().cluster_count);
        if needed > count {
            return Err(Error::NoSpace);
        }
        let mut offset = 0;
        let mut cursor = Cursor::default();
        let mut bytes = [0; 512];
        while needed != 0 && offset < count.div_ceil(8) {
            let size = (count.div_ceil(8) - offset).min(bytes.len() as u64) as usize;
            if self
                .data
                .read(self.bitmap, &mut cursor, offset, &mut bytes[..size])?
                != size
            {
                return Err(Error::Corrupt);
            }
            for (index, &value) in bytes[..size].iter().enumerate() {
                let remaining_bits = count - (offset + index as u64) * 8;
                let mask = u8::MAX >> (8 - remaining_bits.min(8));
                needed = needed.saturating_sub(u64::from((!value & mask).count_ones()));
                if needed == 0 {
                    return Ok(());
                }
            }
            offset += size as u64;
        }
        if needed == 0 {
            Ok(())
        } else {
            Err(Error::NoSpace)
        }
    }

    fn is_allocated(&mut self, cluster: u32) -> Result<bool, Error> {
        let bit = u64::from(cluster.checked_sub(2).ok_or(Error::Corrupt)?);
        let mut value = [0];
        if self
            .data
            .read(self.bitmap, &mut Cursor::default(), bit / 8, &mut value)?
            != 1
        {
            return Err(Error::Corrupt);
        }
        Ok(value[0] & (1 << (bit % 8)) != 0)
    }

    fn set_allocated(&mut self, cluster: u32, allocated: bool) -> Result<(), Error> {
        let bit = u64::from(cluster.checked_sub(2).ok_or(Error::Corrupt)?);
        let mut value = [0];
        self.data
            .read(self.bitmap, &mut Cursor::default(), bit / 8, &mut value)?;
        let mask = 1 << (bit % 8);
        if allocated {
            value[0] |= mask;
        } else {
            value[0] &= !mask;
        }
        self.data
            .write(self.bitmap, &mut Cursor::default(), bit / 8, &value)?;
        Ok(())
    }

    fn set_volume_dirty(&mut self, dirty: bool) -> Result<(), Error> {
        let mut flags = [0; 2];
        self.data.read_raw(0, 106, &mut flags)?;
        let value = u16::from_le_bytes(flags);
        let updated = if dirty { value | 2 } else { value & !2 };
        // A failed preflight read cannot modify the volume. Once we submit
        // the first write, keep the barrier until the clean flag write succeeds.
        self.write_blocked = true;
        self.data.write_raw(0, 106, &updated.to_le_bytes())?;
        if dirty {
            self.data.write_raw(0, 112, &[0xff])?;
        }
        self.write_blocked = dirty;
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct Directory {
    pub(crate) stream: Stream,
    offset: u64,
    cursor: Cursor,
}

impl Directory {
    pub(crate) fn new(stream: Stream) -> Self {
        Self {
            stream,
            offset: 0,
            cursor: Cursor::default(),
        }
    }

    pub(crate) fn next<R, W>(&mut self, data: &mut Data<R, W>) -> Result<Option<Record>, Error>
    where
        R: FnMut(u64, &mut [u8]) -> Result<(), Error>,
        W: FnMut(u64, &[u8]) -> Result<(), Error>,
    {
        // Root discovery precedes loading the volume's up-case table.
        self.next_with_policy(data, false, true, None)
    }

    fn next_with_policy<R, W>(
        &mut self,
        data: &mut Data<R, W>,
        removing: bool,
        at_root: bool,
        upcase: Option<&Upcase>,
    ) -> Result<Option<Record>, Error>
    where
        R: FnMut(u64, &mut [u8]) -> Result<(), Error>,
        W: FnMut(u64, &[u8]) -> Result<(), Error>,
    {
        // An entry set can cross a cluster boundary. Commit its position
        // only after decoding succeeds so a retry sees the primary slot.
        let mut cursor = self.cursor.clone();
        let mut offset = self.offset;
        let mut read_slot = || {
            let mut slot = [0; 32];
            let size = data.read(self.stream, &mut cursor, offset, &mut slot)?;
            if size == 0 {
                return Ok(None);
            }
            if size != slot.len() {
                return Err(Error::Corrupt);
            }
            offset += slot.len() as u64;
            Ok(Some(slot))
        };
        let mut record = scan_record(&mut read_slot, removing, at_root)?;
        if let (Some(Record::File(entry)), Some(table)) = (&mut record, upcase) {
            if table.hash(entry.name.iter().copied()) != entry.name_hash {
                return Err(Error::Corrupt);
            }
            entry.parent = self.stream;
            let entry_bytes = (u64::from(entry.secondary_count) + 1) * 32;
            entry.entry_offset = offset.checked_sub(entry_bytes).ok_or(Error::Corrupt)?;
        }
        self.cursor = cursor;
        self.offset = if record.is_some() {
            offset
        } else {
            self.stream.length
        };
        Ok(record)
    }
}

fn validate_allocated<R, W>(
    data: &mut Data<R, W>,
    bitmap: Stream,
    stream: Stream,
) -> Result<(), Error>
where
    R: FnMut(u64, &mut [u8]) -> Result<(), Error>,
    W: FnMut(u64, &[u8]) -> Result<(), Error>,
{
    validate_allocated_with(data, bitmap, stream, &mut |_, _| Ok(()))
}

fn validate_allocated_with<R, W>(
    data: &mut Data<R, W>,
    bitmap: Stream,
    stream: Stream,
    record_range: &mut impl FnMut(u32, u32) -> Result<(), Error>,
) -> Result<(), Error>
where
    R: FnMut(u64, &mut [u8]) -> Result<(), Error>,
    W: FnMut(u64, &[u8]) -> Result<(), Error>,
{
    let mut cursor = Cursor::default();
    data.validate(stream, |data, first, count| {
        record_range(first, count)?;
        let mut bit = u64::from(first - 2);
        let end = bit + u64::from(count);
        let mut bytes = [0; 128];
        while bit < end {
            let offset = (bit % 8) as usize;
            let count = (end - bit).min((8 * bytes.len() - offset) as u64) as usize;
            let slice = &mut bytes[..(offset + count).div_ceil(8)];
            if data.read(bitmap, &mut cursor, bit / 8, slice)? != slice.len() {
                return Err(Error::Corrupt);
            }
            check_bits(slice, offset, count)?;
            bit += count as u64;
        }
        Ok(())
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::boot::tests::boot_region;
    use super::*;
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
        },
        vec::Vec,
    };

    fn writable_image() -> Rc<RefCell<Vec<[u8; 512]>>> {
        let mut image = vec![[0; 512]; 4096];
        let boot = boot_region();
        image[..12].copy_from_slice(&boot);
        image[12..24].copy_from_slice(&boot);
        image[24][8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        image[24][12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        image[24][16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        image[24][20..24].copy_from_slice(&u32::MAX.to_le_bytes());

        let root = &mut image[56];
        root[0] = 0x81;
        root[20..24].copy_from_slice(&3u32.to_le_bytes());
        root[24..32].copy_from_slice(&505u64.to_le_bytes());
        root[32] = 0x82;
        root[36..40].copy_from_slice(&0xd88e_3a8cu32.to_le_bytes());
        root[52..56].copy_from_slice(&4u32.to_le_bytes());
        root[56..64].copy_from_slice(&260u64.to_le_bytes());
        root[64..70].copy_from_slice(&[0x85, 2, 0x13, 0x35, 0x20, 0]);
        root[96..102].copy_from_slice(&[0xc0, 3, 0, 5, 0xb8, 0x1c]);
        root[104..112].copy_from_slice(&12u64.to_le_bytes());
        root[116..120].copy_from_slice(&5u32.to_le_bytes());
        root[120..128].copy_from_slice(&16u64.to_le_bytes());
        root[128..140].copy_from_slice(&[0xc1, 0, b'a', 0, b'.', 0, b't', 0, b'x', 0, b't', 0]);

        image[57][0] = 0b0000_1111;
        for byte in 0u8..128 {
            let offset = usize::from(byte) * 2;
            image[58][offset..offset + 2]
                .copy_from_slice(&u16::from(byte.to_ascii_uppercase()).to_le_bytes());
        }
        image[58][256..260].copy_from_slice(&[0xff, 0xff, 0x80, 0xff]);
        image[59][..12].copy_from_slice(b"hello world!");
        Rc::new(RefCell::new(image))
    }

    fn add_delete_fixture_entry(
        image: &mut [[u8; 512]],
        parent: usize,
        offset: usize,
        name: &str,
        stream: Stream,
        attrs: u16,
    ) {
        let name: Vec<u16> = name.encode_utf16().collect();
        let upcase = Upcase::parse(&image[58][..260], 0xd88e_3a8c).unwrap();
        let mut record = new_file_set(&name, upcase.hash(name.iter().copied())).unwrap();
        record[4..6].copy_from_slice(&attrs.to_le_bytes());
        super::super::directory::update_file_set(&mut record, stream).unwrap();
        image[parent][offset..offset + record.len()].copy_from_slice(&record);
    }

    pub(crate) fn app_delete_fixture(attrs: u16, alias: bool) -> Rc<RefCell<Vec<[u8; 512]>>> {
        let fixture = writable_image();
        {
            let mut image = fixture.borrow_mut();
            image[57][0] |= 0xf0;
            image[57][1] |= 1;
            add_delete_fixture_entry(
                &mut image,
                56,
                160,
                "apps",
                Stream::new(6, 512, 512, true),
                0x10,
            );
            add_delete_fixture_entry(
                &mut image,
                60,
                0,
                "remove",
                Stream::new(7, 512, 512, true),
                0x10,
            );
            add_delete_fixture_entry(
                &mut image,
                60,
                96,
                "keep",
                Stream::new(if alias { 7 } else { 8 }, 512, 512, true),
                0x10,
            );
            add_delete_fixture_entry(
                &mut image,
                61,
                0,
                "nested",
                Stream::new(9, 512, 512, true),
                0x10,
            );
            add_delete_fixture_entry(
                &mut image,
                63,
                0,
                "data.bin",
                Stream::new(10, 4, 4, true),
                attrs,
            );
            image[64][..4].copy_from_slice(b"gone");
        }
        fixture
    }

    type TransientReader<F> = (Arc<AtomicBool>, F);

    fn transient_reader(
        sectors: Vec<[u8; 512]>,
        fault: u32,
        error: Error,
    ) -> TransientReader<impl FnMut(u32, &mut [u8]) -> Result<(), Error>> {
        let trigger = Arc::new(AtomicBool::new(false));
        let fail = trigger.clone();
        let read = move |lba, out: &mut [u8]| {
            if lba == fault && fail.swap(false, Ordering::AcqRel) {
                return Err(error);
            }
            out.copy_from_slice(&sectors[lba as usize]);
            Ok(())
        };
        (trigger, read)
    }

    #[test]
    fn dirty_barrier_starts_at_first_write_attempt() {
        let error = Error::SdSector {
            sector: 0,
            writing: false,
            command: Some(18),
            status: -7,
        };
        let write_error = Error::SdSector {
            sector: 0,
            writing: true,
            command: Some(25),
            status: -4,
        };
        let (fail, read) = transient_reader(writable_image().take(), 0, error);
        let mut volume =
            crate::Volume::mount_writable_with_io(4096, 512, read, move |lba, data| {
                assert_eq!(lba, 0);
                assert_ne!(data[106] & 2, 0);
                Err(write_error)
            })
            .unwrap();
        let mut f = volume.open_handle("/a.txt").unwrap();
        fail.store(true, Ordering::Release);
        assert_eq!(volume.write_handle(&mut f, b"x"), Err(error));
        assert_eq!(volume.sync_handle(&f), Ok(()));
        // Retrying reaches the first write. Even its failure must block writes.
        assert_eq!(volume.write_handle(&mut f, b"x"), Err(write_error));
        assert_eq!(volume.sync_handle(&f), Err(Error::Dirty));
        assert_eq!(volume.write_handle(&mut f, b"x"), Err(Error::Dirty));
    }

    #[test]
    fn subdirectory_metadata_and_name_errors_are_not_end_of_directory() {
        // Each invalid record is directly before the end marker. A failed scan
        // must not consume the record, including failures after set decoding.
        let results = [0x81, 0x82, 0x83, 0x85].map(|kind| {
            let mut sectors = app_delete_fixture(0, false).take();
            let root = sectors[56];
            sectors[60].fill(0);
            match kind {
                0x81 => sectors[60][..32].copy_from_slice(&root[..32]),
                0x82 => sectors[60][..32].copy_from_slice(&root[32..64]),
                0x83 => sectors[60][..4].copy_from_slice(&[0x83, 1, b'L', 0]),
                _ => {
                    // Checksum-valid set, but the wrong upcased name hash for "x".
                    let set = new_file_set(&[u16::from(b'x')], 0).unwrap();
                    sectors[60][..set.len()].copy_from_slice(&set);
                }
            }
            let mut volume = crate::Volume::mount_with_reader(4096, 512, move |lba, count, out| {
                assert_eq!(count, 1);
                out.copy_from_slice(&sectors[lba as usize]);
                Ok(())
            })
            .unwrap();
            let mut dir = volume.open_dir_handle("/apps").unwrap();
            [0; 2].map(|_| {
                volume
                    .next_dir_handle(&mut dir)
                    .map(|entry| entry.is_some())
            })
        });
        assert_eq!(results, [[Err(Error::Corrupt); 2]; 4]);
    }

    #[test]
    fn directory_read_retry_restarts_at_record_boundary() {
        let mut sectors = writable_image().take();
        // Extend the root directory by one cluster. Move the intact a.txt
        // set to its sector boundary; the stream + name are in the next sector.
        sectors[24][8..12].copy_from_slice(&6u32.to_le_bytes());
        sectors[24][24..28].copy_from_slice(&u32::MAX.to_le_bytes());
        sectors[57][0] |= 1 << 4;
        let root = sectors[56];
        for slot in sectors[56][64..480].chunks_exact_mut(32) {
            slot.fill(0);
            slot[0] = 5;
        }
        sectors[56][480..].copy_from_slice(&root[64..96]);
        sectors[60][..64].copy_from_slice(&root[96..160]);
        // A later slot must not be read after the zero end marker at byte 64.
        sectors[60][96..192].copy_from_slice(&root[64..160]);
        let (fail, mut read) = transient_reader(sectors, 60, Error::Io);
        let mut volume = crate::Volume::mount_with_reader(4096, 512, move |lba, n, out| {
            assert_eq!(n, 1);
            read(lba, out)
        })
        .unwrap();
        let expected = volume.stat("/a.txt").unwrap();
        let mut dir = volume.open_dir_handle("/").unwrap();
        fail.store(true, Ordering::Release);
        assert_eq!(volume.next_dir_handle(&mut dir), Err(Error::Io));
        assert_eq!(volume.next_dir_handle(&mut dir), Ok(Some(expected)));
        assert_eq!(volume.next_dir_handle(&mut dir), Ok(None));
        assert_eq!(volume.next_dir_handle(&mut dir), Ok(None));
    }

    #[test]
    fn valid_boot_copies_must_agree_on_volume_serial() {
        let image = writable_image();
        {
            let mut sectors = image.borrow_mut();
            // Both are individually valid copies; only the serial differs.
            sectors[12][100..104].copy_from_slice(&0x20202020u32.to_le_bytes());
            // Computed independently for boot_region() with the new serial.
            for word in sectors[23].chunks_exact_mut(4) {
                word.copy_from_slice(&0x229a_3472u32.to_le_bytes());
            }
        }
        for recovery in [false, true] {
            let read = read_fixture(image.clone());
            assert_eq!(
                Mounted::open_read(4096, 512, read, recovery).err(),
                Some(Error::InvalidBoot)
            );
        }
        let read = read_fixture(image.clone());
        let write = write_fixture(image, None);
        assert_eq!(
            Mounted::open_writable(4096, 512, read, write).err(),
            Some(Error::InvalidBoot)
        );
    }

    #[test]
    fn recovery_preserves_backup_failure_status() {
        let mut sectors = writable_image().take();
        // A bad primary checksum calls for recovery from the backup.
        sectors[11][0] ^= 1;
        let error = Error::SdSector {
            sector: 12,
            writing: false,
            command: Some(18),
            status: -7,
        };
        let read = move |lba: u64, out: &mut [u8]| {
            if lba == 12 {
                return Err(error);
            }
            out.copy_from_slice(&sectors[lba as usize]);
            Ok(())
        };
        assert_eq!(Mounted::open_read(4096, 512, read, true).err(), Some(error));
    }

    #[test]
    fn reader_only_mutations_never_latch_a_dirty_volume() {
        let sectors = writable_image().take();
        let mut volume = crate::Volume::mount_with_reader(4096, 512, move |lba, n, out| {
            let sectors = &sectors[lba as usize..][..usize::from(n)];
            for (sector, dst) in sectors.iter().zip(out.chunks_exact_mut(512)) {
                dst.copy_from_slice(sector);
            }
            Ok(())
        })
        .unwrap();
        let mut file = volume.open_handle("/a.txt").unwrap();
        assert_eq!(volume.write_handle(&mut file, b"x"), Err(Error::ReadOnly));
        assert_eq!(volume.sync_handle(&file), Ok(()));
        assert_eq!(volume.truncate_handle(&mut file, 1), Err(Error::ReadOnly));
        assert_eq!(volume.sync_handle(&file), Ok(()));
        assert!(matches!(volume.create_file("/new"), Err(Error::ReadOnly)));
        assert_eq!(volume.sync_handle(&file), Ok(()));
        assert_eq!(volume.write_handle(&mut file, b"x"), Err(Error::ReadOnly));
        let mut bytes = [0; 12];
        assert_eq!(volume.read_handle(&mut file, &mut bytes), Ok(12));
        assert_eq!(&bytes, b"hello world!");
    }

    #[test]
    fn deletion_removes_a_nested_tree_and_releases_only_its_clusters() {
        let image = app_delete_fixture(0x20, false);
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut m = Mounted::open_writable(4096, 512, read, write).unwrap();
        assert_eq!(m.remove_directory_tree("/"), Err(Error::InvalidPath));
        assert_eq!(m.remove_directory_tree("/a.txt"), Err(Error::NotDirectory));
        m.remove_directory_tree("APPS/REMOVE").unwrap();
        let bytes = image.borrow();
        assert_eq!(bytes[60][0], 0x05);
        assert_eq!(bytes[60][32], 0x40);
        assert_eq!(bytes[60][64], 0x41);
        for cluster in 2..=10 {
            let index = cluster - 2;
            assert_eq!(
                bytes[57][index / 8] & (1 << (index % 8)) != 0,
                !matches!(cluster, 7 | 9 | 10),
            );
        }
        drop(bytes);
        drop(m);
        let mut m = Mounted::open_writable(
            4096,
            512,
            read_fixture(image.clone()),
            write_fixture(image, None),
        )
        .unwrap();
        assert!(matches!(m.lookup("/apps/remove"), Err(Error::NotFound)));
        assert!(m.lookup("/apps/keep").unwrap().directory());
        let keep = m.lookup("/a.txt").unwrap();
        let mut contents = [0; 12];
        assert_eq!(
            m.data
                .read(keep.stream, &mut Cursor::default(), 0, &mut contents),
            Ok(12)
        );
        assert_eq!(&contents, b"hello world!");
        assert_eq!(
            m.remove_directory_tree("/apps/remove"),
            Err(Error::NotFound)
        );
    }

    #[test]
    fn delete_preflight_does_not_write_on_alias_or_read_only_child() {
        for (attrs, alias, error) in [(0x21, false, Error::ReadOnly), (0x20, true, Error::Corrupt)]
        {
            let image = app_delete_fixture(attrs, alias);
            let before = image.borrow().clone();
            let mut m = Mounted::open_writable(
                4096,
                512,
                read_fixture(image.clone()),
                write_fixture(image.clone(), None),
            )
            .unwrap();
            assert_eq!(m.remove_directory_tree("apps/remove"), Err(error));
            assert!(!m.write_blocked);
            assert!(*image.borrow() == before);
        }
    }

    #[test]
    fn interrupted_tree_delete_leaves_the_mount_dirty_and_blocks_further_writes() {
        let mut completed = false;
        for fail_at in 0..32 {
            let image = app_delete_fixture(0x20, false);
            let count = Rc::new(core::cell::Cell::new(0));
            let mut m = Mounted::open_writable(4096, 512, read_fixture(image.clone()), {
                let image = image.clone();
                let count = count.clone();
                move |lba, data: &[u8]| {
                    let n = count.get();
                    count.set(n + 1);
                    if n == fail_at {
                        return Err(Error::Io);
                    }
                    image.borrow_mut()[lba as usize].copy_from_slice(data);
                    Ok(())
                }
            })
            .unwrap();
            match m.remove_directory_tree("/apps/remove") {
                Ok(()) => {
                    completed = true;
                    break;
                }
                Err(error) => assert_eq!(error, Error::Io),
            }
            assert_eq!(m.remove_directory_tree("/apps/keep"), Err(Error::Dirty));
            if fail_at != 0 {
                assert!(matches!(
                    Mounted::open_writable(
                        4096,
                        512,
                        read_fixture(image.clone()),
                        write_fixture(image.clone(), None),
                    ),
                    Err(Error::Dirty)
                ));
            }
            assert_eq!(image.borrow()[60][96], 0x85);
            assert_eq!(image.borrow()[57][0] & (1 << 6), 1 << 6);
        }
        assert!(completed);
    }

    #[test]
    #[ignore = "requires the independently formatted disposable exFAT deletion image"]
    fn independently_formatted_image_tree_delete() {
        use std::{
            env,
            fs::OpenOptions,
            io::{Read, Seek, SeekFrom, Write},
        };
        let path = env::var_os("OGC_EXFAT_DELETE_IMAGE").expect("disposable image required");
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        let image = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let count = image.metadata().unwrap().len() / 512;
        let mut writer = image.try_clone().unwrap();
        let mut reader = image.try_clone().unwrap();
        let mut volume = crate::Volume::mount_writable_with_io(
            count,
            512,
            move |lba, out| {
                reader
                    .seek(SeekFrom::Start(u64::from(lba) * 512))
                    .map_err(|_| Error::Io)?;
                reader.read_exact(out).map_err(|_| Error::Io)
            },
            move |lba, bytes| {
                writer
                    .seek(SeekFrom::Start(u64::from(lba) * 512))
                    .map_err(|_| Error::Io)?;
                writer.write_all(bytes).map_err(|_| Error::Io)
            },
        )
        .unwrap();
        assert!(volume.stat("/apps/delete/nested/payload.bin").unwrap().size > 4096);
        assert!(volume.stat("/apps/keep/sentinel.txt").is_ok());
        let mut old = volume
            .open_handle("/apps/delete/nested/payload.bin")
            .unwrap();
        volume.remove_directory_tree("/apps/delete").unwrap();
        assert_eq!(
            volume.read_handle(&mut old, &mut [0]),
            Err(Error::InvalidHandle)
        );
        drop(volume);
        image.sync_all().unwrap();
        let mut reader = std::fs::File::open(&path).unwrap();
        let mut volume = crate::Volume::mount_with_reader(count, 512, move |lba, _, out| {
            reader
                .seek(SeekFrom::Start(u64::from(lba) * 512))
                .map_err(|_| Error::Io)?;
            reader.read_exact(out).map_err(|_| Error::Io)
        })
        .unwrap();
        assert!(matches!(volume.stat("/apps/delete"), Err(Error::NotFound)));
        let mut kept = volume.open("/apps/keep/sentinel.txt").unwrap();
        let mut output = [0; 32];
        let size = kept.read(&mut output).unwrap();
        assert_eq!(&output[..size], b"keep this file");
    }

    fn read_fixture(
        image: Rc<RefCell<Vec<[u8; 512]>>>,
    ) -> impl FnMut(u64, &mut [u8]) -> Result<(), Error> {
        move |lba, out| {
            out.copy_from_slice(&image.borrow()[lba as usize]);
            Ok(())
        }
    }

    fn write_fixture(
        image: Rc<RefCell<Vec<[u8; 512]>>>,
        fail_sector: Option<u64>,
    ) -> impl FnMut(u64, &[u8]) -> Result<(), Error> {
        move |lba, data| {
            if fail_sector == Some(lba) {
                return Err(Error::Io);
            }
            image.borrow_mut()[lba as usize].copy_from_slice(data);
            Ok(())
        }
    }

    #[test]
    fn test_mount_rejects_free_root_cluster() {
        let region = boot_region();
        let run = |bits| {
            Mounted::open(4096, 512, |lba, out: &mut [u8]| {
                out.fill(0);
                match lba {
                    0..=23 => out.copy_from_slice(&region[(lba % 12) as usize]),
                    24 => out[8..20].fill(0xff),
                    56 => {
                        out[0] = 0x81;
                        out[20] = 3;
                        out[24..26].copy_from_slice(&505u16.to_le_bytes());
                        out[32] = 0x82;
                        out[36..40].copy_from_slice(&0xd88e_3a8cu32.to_le_bytes());
                        out[52] = 4;
                        out[56..58].copy_from_slice(&260u16.to_le_bytes());
                        out[64..70].copy_from_slice(&[0x85, 2, 0x13, 0x35, 0x20, 0]);
                        out[96..102].copy_from_slice(&[0xc0, 3, 0, 5, 0xb8, 0x1c]);
                        out[104] = 12;
                        out[116] = 5;
                        out[120] = 16;
                        out[128..140].copy_from_slice(&[
                            0xc1, 0, b'a', 0, b'.', 0, b't', 0, b'x', 0, b't', 0,
                        ]);
                    }
                    57 => out[0] = bits,
                    58 => {
                        for b in 0u8..128 {
                            let i = usize::from(b) * 2;
                            out[i] = b.to_ascii_uppercase();
                        }
                        out[256..260].copy_from_slice(&[0xff, 0xff, 0x80, 0xff]);
                    }
                    _ => return Err(Error::Io),
                }
                Ok(())
            })
            .and_then(|mut mount| {
                let file = mount.lookup("/A.TXT")?;
                assert_eq!(file.stream, Stream::new(5, 16, 12, true));
                assert_eq!(mount.lookup("missing"), Err(Error::NotFound));
                assert_eq!(mount.lookup("/a.txt/child"), Err(Error::NotDirectory));
                assert_eq!(mount.lookup("/../a.txt"), Err(Error::InvalidPath));
                Ok(())
            })
        };
        assert_eq!(run(0b1111), Ok(()));
        assert_eq!(run(0b1110), Err(Error::Corrupt));
    }

    #[test]
    fn test_writable_mount_ignores_stale_backup_dirty_flag() {
        let image = writable_image();
        image.borrow_mut()[12][106] |= 2;
        image.borrow_mut()[12][112] = 50;
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut file = mounted.lookup("a.txt").unwrap();
        mounted
            .write_file(&mut file, &mut Cursor::default(), 0, b"x")
            .unwrap();
        assert_eq!(image.borrow()[12][106] & 2, 2);
    }

    #[test]
    fn test_growth_without_space_does_not_modify_image() {
        let image = writable_image();
        image.borrow_mut()[57].fill(0xff);
        image.borrow_mut()[57][1] &= !1;
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut file = mounted.lookup("a.txt").unwrap();
        let before = image.borrow().clone();
        assert_eq!(
            mounted.write_file(&mut file, &mut Cursor::default(), 1024, b"x"),
            Err(Error::NoSpace)
        );
        assert!(*image.borrow() == before);
        assert_eq!(mounted.truncate_file(&mut file, 1025), Err(Error::NoSpace));
        assert!(*image.borrow() == before);
        assert_eq!(
            mounted.write_file(&mut file, &mut Cursor::default(), 0, b"x"),
            Ok(1)
        );
    }

    #[test]
    fn test_readonly_file_rejects_write_and_truncate() {
        let image = writable_image();
        {
            let mut image = image.borrow_mut();
            let record = &mut image[56][64..160];
            record[4] |= 1;
            super::super::directory::update_file_set(record, Stream::new(5, 16, 12, true)).unwrap();
        }
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut file = mounted.lookup("a.txt").unwrap();
        let before = image.borrow().clone();
        assert_eq!(
            mounted.write_file(&mut file, &mut Cursor::default(), 0, b"x"),
            Err(Error::ReadOnly)
        );
        assert_eq!(mounted.truncate_file(&mut file, 0), Err(Error::ReadOnly));
        assert!(*image.borrow() == before);
    }

    #[test]
    fn test_fat_cursor_follows_reallocated_chain() {
        let image = writable_image();
        image.borrow_mut()[57][0] |= 1 << 4;
        let read = read_fixture(image.clone());
        let write = write_fixture(image, None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut file = mounted.lookup("a.txt").unwrap();
        let mut stale = mounted.lookup("a.txt").unwrap();
        let mut cursor = Cursor::default();
        let mut byte = [0];
        mounted
            .write_file(&mut file, &mut Cursor::default(), 512, b"a")
            .unwrap();
        mounted.refresh_entry(&mut stale).unwrap();
        mounted
            .data
            .read(stale.stream, &mut cursor, 512, &mut byte)
            .unwrap();
        assert_eq!(&byte, b"a");
        mounted.truncate_file(&mut file, 0).unwrap();
        let mut other = mounted.create_file("other.txt").unwrap();
        mounted
            .write_file(&mut other, &mut Cursor::default(), 512, b"b")
            .unwrap();
        mounted
            .write_file(&mut file, &mut Cursor::default(), 512, b"c")
            .unwrap();
        mounted.refresh_entry(&mut stale).unwrap();
        mounted
            .data
            .read(stale.stream, &mut cursor, 512, &mut byte)
            .unwrap();
        assert_eq!(&byte, b"c");
    }

    #[test]
    fn test_write_grows_contiguous_file_and_survives_remount() {
        let image = writable_image();
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut entry = mounted.lookup("/a.txt").unwrap();
        let mut second_handle_entry = mounted.lookup("/a.txt").unwrap();
        assert_eq!(entry.entry_offset, 64);
        assert_eq!(
            mounted.write_file(&mut entry, &mut Cursor::default(), 514, b"XYZ"),
            Ok(3)
        );
        assert_eq!(entry.stream, Stream::new(5, 517, 517, true));
        assert_eq!(
            mounted.write_file(&mut second_handle_entry, &mut Cursor::default(), 517, b"!"),
            Ok(1)
        );
        assert_eq!(second_handle_entry.stream, Stream::new(5, 518, 518, true));
        assert_ne!(image.borrow()[57][0] & 0b0001_0000, 0);
        assert_eq!(
            u16::from_le_bytes(image.borrow()[0][106..108].try_into().unwrap()) & 2,
            0
        );
        drop(mounted);

        let read = read_fixture(image.clone());
        let mut reopened = Mounted::open(4096, 512, read).unwrap();
        let entry = reopened.lookup("/a.txt").unwrap();
        assert_eq!(entry.stream, Stream::new(5, 518, 518, true));
        let mut bytes = vec![0; 518];
        assert_eq!(
            reopened
                .data
                .read(entry.stream, &mut Cursor::default(), 0, &mut bytes),
            Ok(518)
        );
        assert_eq!(&bytes[..12], b"hello world!");
        assert!(bytes[12..514].iter().all(|&byte| byte == 0));
        assert_eq!(&bytes[514..], b"XYZ!");
    }

    #[test]
    fn test_write_failure_leaves_volume_dirty_and_blocks_more_writes() {
        let image = writable_image();
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), Some(60));
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut entry = mounted.lookup("/a.txt").unwrap();
        assert_eq!(
            mounted.write_file(&mut entry, &mut Cursor::default(), 514, b"XYZ"),
            Err(Error::Io)
        );
        assert_ne!(
            u16::from_le_bytes(image.borrow()[0][106..108].try_into().unwrap()) & 2,
            0
        );
        assert_eq!(
            mounted.write_file(&mut entry, &mut Cursor::default(), 0, b"x"),
            Err(Error::Dirty)
        );
        drop(mounted);
        let read = read_fixture(image.clone());
        let write = write_fixture(image, None);
        assert!(matches!(
            Mounted::open_writable(4096, 512, read, write),
            Err(Error::Dirty)
        ));
    }

    #[test]
    fn test_write_growth_converts_contiguous_file_to_fragmented_chain() {
        let image = writable_image();
        image.borrow_mut()[57][0] |= 1 << 4;
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut entry = mounted.lookup("/a.txt").unwrap();
        assert_eq!(
            mounted.write_file(&mut entry, &mut Cursor::default(), 514, b"XYZ"),
            Ok(3)
        );
        assert_eq!(entry.stream, Stream::new(5, 517, 517, false));
        assert_eq!(
            u32::from_le_bytes(image.borrow()[24][20..24].try_into().unwrap()),
            7
        );
        assert_eq!(
            u32::from_le_bytes(image.borrow()[24][28..32].try_into().unwrap()),
            u32::MAX
        );
        drop(mounted);

        let read = read_fixture(image);
        let mut reopened = Mounted::open(4096, 512, read).unwrap();
        let entry = reopened.lookup("/a.txt").unwrap();
        assert_eq!(entry.stream, Stream::new(5, 517, 517, false));
        let mut bytes = vec![0; 517];
        assert_eq!(
            reopened
                .data
                .read(entry.stream, &mut Cursor::default(), 0, &mut bytes),
            Ok(517)
        );
        assert_eq!(&bytes[..12], b"hello world!");
        assert!(bytes[12..514].iter().all(|&byte| byte == 0));
        assert_eq!(&bytes[514..], b"XYZ");
    }

    #[test]
    fn test_create_write_and_remount_new_file() {
        let image = writable_image();
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut entry = mounted.create_file("/new.txt").unwrap();
        assert_eq!(entry.entry_offset, 160);
        assert_eq!(
            mounted.write_file(&mut entry, &mut Cursor::default(), 0, b"new file"),
            Ok(8)
        );
        assert_eq!(mounted.create_file("new.txt"), Err(Error::AlreadyExists));
        drop(mounted);

        let read = read_fixture(image);
        let mut reopened = Mounted::open(4096, 512, read).unwrap();
        let entry = reopened.lookup("/new.txt").unwrap();
        assert_eq!(entry.stream.length, 8);
        let mut bytes = [0; 8];
        assert_eq!(
            reopened
                .data
                .read(entry.stream, &mut Cursor::default(), 0, &mut bytes),
            Ok(8)
        );
        assert_eq!(&bytes, b"new file");
    }

    #[test]
    fn test_interrupt_each_sector_of_fragmented_growth_and_shrink() {
        use core::cell::Cell;

        for shrink in [false, true] {
            for fail_at in 0..64 {
                let image = writable_image();
                image.borrow_mut()[57][0] |= 1 << 4;
                if shrink {
                    let mut setup = Mounted::open_writable(
                        4096,
                        512,
                        read_fixture(image.clone()),
                        write_fixture(image.clone(), None),
                    )
                    .unwrap();
                    let mut entry = setup.lookup("a.txt").unwrap();
                    setup.truncate_file(&mut entry, 1100).unwrap();
                }

                let writes = Cell::new(0);
                let mut mounted =
                    Mounted::open_writable(4096, 512, read_fixture(image.clone()), |lba, data| {
                        let n = writes.get();
                        writes.set(n + 1);
                        if n == fail_at {
                            return Err(Error::Io);
                        }
                        image.borrow_mut()[lba as usize].copy_from_slice(data);
                        let image = image.borrow();
                        let length = u64::from_le_bytes(image[56][120..128].try_into().unwrap());
                        let bits = image[57][0];
                        if shrink && length != 0 {
                            assert_eq!(bits & 0b0110_1000, 0b0110_1000, "still-live clusters");
                        }
                        if !shrink && bits & 0b0110_0000 != 0 {
                            let fat = |cluster: usize| {
                                u32::from_le_bytes(
                                    image[24][cluster * 4..cluster * 4 + 4].try_into().unwrap(),
                                )
                            };
                            assert_eq!((fat(5), fat(7), fat(8)), (7, 8, u32::MAX));
                        }
                        Ok(())
                    })
                    .unwrap();
                let mut entry = mounted.lookup("a.txt").unwrap();
                let result = mounted.truncate_file(&mut entry, if shrink { 0 } else { 1100 });
                drop(mounted);
                if result == Ok(()) {
                    assert!(writes.get() > 3);
                    break;
                }
                assert_eq!(result, Err(Error::Io));
                let reopened = Mounted::open_writable(
                    4096,
                    512,
                    read_fixture(image.clone()),
                    write_fixture(image.clone(), None),
                );
                if fail_at == 0 {
                    assert!(reopened.is_ok(), "no sector changed");
                } else {
                    assert!(matches!(reopened, Err(Error::Dirty)));
                }
                assert!(
                    fail_at < 63,
                    "operation did not finish within the failure sweep"
                );
            }
        }
    }

    #[test]
    #[ignore = "requires the disposable image from scripts/test-exfat-exfatprogs.sh"]
    fn test_exfatprogs_image_when_supplied() {
        use std::{
            env,
            fs::OpenOptions,
            io::{Read, Seek, SeekFrom, Write},
        };
        let path = env::var_os("OGC_EXFAT_TEST_IMAGE")
            .expect("run scripts/test-exfat-exfatprogs.sh to supply a disposable fixture");
        let width: usize = env::var("OGC_EXFAT_TEST_SECTOR").unwrap().parse().unwrap();
        assert!(matches!(width, 512 | 1024 | 2048 | 4096));
        assert!(std::fs::symlink_metadata(&path).unwrap().is_file());
        let medium = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .unwrap();
        let count = medium.metadata().unwrap().len() / width as u64;
        let mut input = medium.try_clone().unwrap();
        let mut output = medium.try_clone().unwrap();
        let mut read = |lba, sector: &mut [u8]| {
            input
                .seek(SeekFrom::Start(lba * width as u64))
                .map_err(|_| Error::Io)?;
            input.read_exact(sector).map_err(|_| Error::Io)
        };
        let write = |lba, sector: &[u8]| {
            output
                .seek(SeekFrom::Start(lba * width as u64))
                .map_err(|_| Error::Io)?;
            output.write_all(sector).map_err(|_| Error::Io)
        };
        let mut mounted = Mounted::open_writable(count, width, &mut read, write).unwrap();
        let mut entry = mounted.create_file("/Fixture.txt").unwrap();
        mounted
            .write_file(
                &mut entry,
                &mut Cursor::default(),
                7,
                b"exfatprogs round trip",
            )
            .unwrap();
        mounted.truncate_file(&mut entry, 26).unwrap();
        drop(mounted);
        let mut mounted = Mounted::open(count, width, read).unwrap();
        let entry = mounted.lookup("/FIXTURE.TXT").unwrap();
        let mut bytes = [0; 26];
        assert_eq!(
            mounted
                .data
                .read(entry.stream, &mut Cursor::default(), 0, &mut bytes),
            Ok(26)
        );
        assert_eq!(&bytes[7..], b"exfatprogs round tr");
        medium.sync_all().unwrap();
    }

    #[test]
    fn test_truncate_frees_clusters_and_persists_empty_file() {
        let image = writable_image();
        let read = read_fixture(image.clone());
        let write = write_fixture(image.clone(), None);
        let mut mounted = Mounted::open_writable(4096, 512, read, write).unwrap();
        let mut entry = mounted.lookup("/a.txt").unwrap();
        mounted.truncate_file(&mut entry, 0).unwrap();
        assert_eq!(entry.stream, Stream::new(0, 0, 0, false));
        assert_eq!(image.borrow()[57][0] & 0b0000_1000, 0);
        drop(mounted);

        let read = read_fixture(image);
        let mut reopened = Mounted::open(4096, 512, read).unwrap();
        assert_eq!(
            reopened.lookup("/a.txt").unwrap().stream,
            Stream::new(0, 0, 0, false)
        );
    }

    #[test]
    #[ignore = "requires a disposable independently formatted exFAT image with /nincfg.bin"]
    fn independent_nincfg_image_read_only() {
        use std::{
            env,
            fs::File,
            io::{Read, Seek, SeekFrom},
        };
        let path = env::var_os("OGC_EXFAT_TEST_IMAGE").expect("fixture path required");
        let width: usize = env::var("OGC_EXFAT_TEST_SECTOR").unwrap().parse().unwrap();
        let mut input = File::open(path).unwrap();
        let count = input.metadata().unwrap().len() / width as u64;
        let read = move |lba, out: &mut [u8]| {
            input
                .seek(SeekFrom::Start(lba * width as u64))
                .map_err(|_| Error::Io)?;
            input.read_exact(out).map_err(|_| Error::Io)
        };
        let mut mounted = Mounted::open(count, width, read).unwrap();
        let entry = mounted.lookup("/nincfg.bin").unwrap();
        let expected = include_bytes!("../../../ogc-nincfg/tests/fixtures/nintendont-v11.bin");
        let mut output = [0; 548];
        assert_eq!(
            mounted
                .data
                .read(entry.stream, &mut Cursor::default(), 0, &mut output),
            Ok(output.len())
        );
        assert_eq!(&output, expected);
    }
}
