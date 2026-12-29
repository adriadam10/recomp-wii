//! Vertex loading: turns the game's packed vertex data (direct in the stream, or indices into
//! arrays in memory) into one fixed layout the renderer's vertex shader reads.

use crate::frame::Topology;
use wii_runtime::Mem;

/// Command-processor register numbers the vertex loader reads.
pub mod cp {
    pub const MATRIX_INDEX_A: usize = 0x30;
    pub const MATRIX_INDEX_B: usize = 0x40;
    pub const VCD_LOW: usize = 0x50;
    pub const VCD_HIGH: usize = 0x60;
    pub const VAT_A: usize = 0x70;
    pub const VAT_B: usize = 0x80;
    pub const VAT_C: usize = 0x90;
    pub const ARRAY_BASE: usize = 0xA0;
    pub const ARRAY_STRIDE: usize = 0xB0;
}

/// One decoded vertex. Matrix indices are already resolved: per-vertex ones when the vertex
/// has them, the current defaults otherwise. A vertex without colours is white.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub binormal: [f32; 3],
    pub tangent: [f32; 3],
    pub color: [[u8; 4]; 2],
    pub texcoord: [[f32; 2]; 8],
    /// Position matrix row, then texture matrix rows 0–7, then the corner of a line or point
    /// this vertex is (see [`primitive`]; 0 in a triangle's), then padding.
    pub matrix: [u8; 12],
}

/// Where a vertex says which corner of a line's or a point's rectangle it is.
pub const CORNER: usize = std::mem::offset_of!(Vertex, matrix) + 9;

/// Vertices a line segment becomes (see [`primitive`]).
pub const LINE_VERTICES: u32 = 5;
/// Vertices a point becomes.
pub const POINT_VERTICES: u32 = 4;

pub const VERTEX_SIZE: usize = std::mem::size_of::<Vertex>();
const _: () = assert!(VERTEX_SIZE == 132);

impl Vertex {
    pub fn as_bytes(&self) -> &[u8] {
        // Plain floats and bytes with no padding.
        unsafe { std::slice::from_raw_parts((self as *const Vertex).cast::<u8>(), VERTEX_SIZE) }
    }
}

/// The parts of the vertex arrays that decoding read, for each array (see [`cp::ARRAY_BASE`])
/// the lowest address and the end of the highest, as the addresses the command stream gave.
#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub arrays: [(u32, u32); 12],
    /// Something indexed outside RAM, which reads as zeros.
    pub outside: bool,
}

impl Default for Footprint {
    fn default() -> Self {
        Footprint { arrays: [(u32::MAX, 0); 12], outside: false }
    }
}

impl Footprint {
    #[inline]
    fn note(&mut self, array: usize, address: u32, len: u32) {
        let a = &mut self.arrays[array];
        a.0 = a.0.min(address);
        a.1 = a.1.max(address.wrapping_add(len));
    }

    /// The arrays that were read, with the range of each.
    pub fn used(&self) -> impl Iterator<Item = (usize, u32, u32)> + '_ {
        self.arrays.iter().enumerate().filter(|(_, a)| a.0 < a.1).map(|(i, a)| (i, a.0, a.1))
    }
}

/// How one attribute is stored.
#[derive(Clone, Copy, Debug, Default)]
struct Attr {
    /// 0 absent, 1 direct, 2 8-bit index, 3 16-bit index.
    desc: u32,
    /// Component format: 0 u8, 1 s8, 2 u16, 3 s16, 4 f32. For colours, the colour format.
    format: u32,
    /// Components per element.
    count: u32,
    /// Fixed-point scale.
    scale: f32,
    /// Array number for indexed attributes.
    array: usize,
}

impl Attr {
    /// Bytes of one element stored directly.
    fn element_size(&self, color: bool) -> usize {
        if color {
            match self.format {
                0 | 3 => 2,
                1 | 4 => 3,
                _ => 4,
            }
        } else {
            self.count as usize * component_size(self.format)
        }
    }

    /// Bytes this attribute takes in the vertex stream.
    fn stream_size(&self, color: bool, indices: usize) -> usize {
        match self.desc {
            0 => 0,
            1 => self.element_size(color),
            2 => indices,
            _ => 2 * indices,
        }
    }
}

fn component_size(format: u32) -> usize {
    match format {
        0 | 1 => 1,
        2 | 3 => 2,
        _ => 4,
    }
}

#[inline(always)]
fn read_color(b: &[u8], format: u32) -> [u8; 4] {
    let x5 = |v: u16| ((v << 3) | (v >> 2)) as u8;
    let x6 = |v: u32| ((v << 2) | (v >> 4)) as u8;
    match format {
        0 => {
            let v = u16::from_be_bytes([b[0], b[1]]);
            [x5(v >> 11), ((v >> 5 & 0x3F) << 2 | (v >> 9 & 3)) as u8, x5(v & 0x1F), 255]
        }
        1 | 2 => [b[0], b[1], b[2], 255],
        3 => {
            let v = u16::from_be_bytes([b[0], b[1]]);
            let n = |s: u16| ((v >> s) & 0xF) as u8 * 0x11;
            [n(12), n(8), n(4), n(0)]
        }
        4 => {
            let v = u32::from_be_bytes([0, b[0], b[1], b[2]]);
            [x6(v >> 18 & 0x3F), x6(v >> 12 & 0x3F), x6(v >> 6 & 0x3F), x6(v & 0x3F)]
        }
        _ => [b[0], b[1], b[2], b[3]],
    }
}

/// The vertex layout for one draw, from the current descriptors and attribute tables.
#[derive(Clone, Debug)]
pub struct Loader {
    position_matrix: bool,
    texture_matrix: [bool; 8],
    position: Attr,
    normal: Attr,
    /// With normal/binormal/tangent, each vector has its own index.
    normal_three_indices: bool,
    colors: [Attr; 2],
    texcoords: [Attr; 8],
    default_matrix: [u8; 9],
    /// Bytes per vertex in the stream.
    pub size: usize,
}

impl Loader {
    pub fn new(cp_regs: &[u32; 256], vat: usize) -> Loader {
        let low = cp_regs[cp::VCD_LOW];
        let high = cp_regs[cp::VCD_HIGH];
        let a = cp_regs[cp::VAT_A + vat];
        let b = cp_regs[cp::VAT_B + vat];
        let c = cp_regs[cp::VAT_C + vat];
        let byte_dequant = (a >> 30) & 1 != 0;
        let scale = |format: u32, shift: u32| -> f32 {
            match format {
                0 | 1 if !byte_dequant => 1.0,
                0..=3 => 1.0 / (1u32 << (shift & 31).min(31)) as f32,
                _ => 1.0,
            }
        };

        let position = Attr {
            desc: (low >> 9) & 3,
            format: (a >> 1) & 7,
            count: if a & 1 != 0 { 3 } else { 2 },
            scale: scale((a >> 1) & 7, (a >> 4) & 0x1F),
            array: 0,
        };
        let normal_format = (a >> 10) & 7;
        let normal_scale = match normal_format {
            0 => 1.0 / 128.0,
            1 => 1.0 / 64.0,
            2 => 1.0 / 32768.0,
            3 => 1.0 / 16384.0,
            _ => 1.0,
        };
        let nbt = (a >> 9) & 1 != 0;
        let normal = Attr { desc: (low >> 11) & 3, format: normal_format, count: if nbt { 9 } else { 3 }, scale: normal_scale, array: 1 };
        let colors = [
            Attr { desc: (low >> 13) & 3, format: (a >> 14) & 7, count: 4, scale: 1.0, array: 2 },
            Attr { desc: (low >> 15) & 3, format: (a >> 18) & 7, count: 4, scale: 1.0, array: 3 },
        ];
        // (two-component flag, format, shift) for each texture coordinate set.
        let tex: [(u32, u32, u32); 8] = [
            (a >> 21, a >> 22, a >> 25),
            (b, b >> 1, b >> 4),
            (b >> 9, b >> 10, b >> 13),
            (b >> 18, b >> 19, b >> 22),
            (b >> 27, b >> 28, c),
            (c >> 5, c >> 6, c >> 9),
            (c >> 14, c >> 15, c >> 18),
            (c >> 23, c >> 24, c >> 27),
        ];
        let texcoords = std::array::from_fn(|i| {
            let (two, format, shift) = tex[i];
            let format = format & 7;
            Attr {
                desc: (high >> (2 * i)) & 3,
                format,
                count: if two & 1 != 0 { 2 } else { 1 },
                scale: scale(format, shift & 0x1F),
                array: 4 + i,
            }
        });

        let ma = cp_regs[cp::MATRIX_INDEX_A];
        let mb = cp_regs[cp::MATRIX_INDEX_B];
        let mut default_matrix = [0u8; 9];
        default_matrix[0] = (ma & 0x3F) as u8;
        for i in 0..4 {
            default_matrix[1 + i] = ((ma >> (6 + 6 * i)) & 0x3F) as u8;
            default_matrix[5 + i] = ((mb >> (6 * i)) & 0x3F) as u8;
        }

        let position_matrix = low & 1 != 0;
        let texture_matrix = std::array::from_fn(|i| (low >> (1 + i)) & 1 != 0);
        let normal_three_indices = nbt && (a >> 31) != 0;

        let mut size = position_matrix as usize + texture_matrix.iter().filter(|&&t| t).count();
        size += position.stream_size(false, 1);
        size += normal.stream_size(false, if normal_three_indices { 3 } else { 1 });
        size += colors.iter().map(|c| c.stream_size(true, 1)).sum::<usize>();
        size += texcoords.iter().map(|t| t.stream_size(false, 1)).sum::<usize>();

        Loader { position_matrix, texture_matrix, position, normal, normal_three_indices, colors, texcoords, default_matrix, size }
    }

    /// Decodes `count` vertices from `data` (which holds exactly `count * size` bytes),
    /// appending them to `out`, and notes in `footprint` what it read from arrays.
    ///
    /// One attribute at a time, for all the vertices: how it is stored is looked at once, not
    /// again for each vertex.
    pub fn decode(&self, data: &[u8], count: usize, cp_regs: &[u32; 256], mem: Mem, out: &mut Vec<u8>, footprint: &mut Footprint) {
        const POSITION: usize = std::mem::offset_of!(Vertex, position);
        const NORMAL: usize = std::mem::offset_of!(Vertex, normal);
        const COLOR: usize = std::mem::offset_of!(Vertex, color);
        const TEXCOORD: usize = std::mem::offset_of!(Vertex, texcoord);
        const MATRIX: usize = std::mem::offset_of!(Vertex, matrix);

        let mut template = Vertex { color: [[255; 4]; 2], ..Vertex::default() };
        template.matrix[..9].copy_from_slice(&self.default_matrix);
        let first = out.len();
        out.reserve(count * VERTEX_SIZE);
        for _ in 0..count {
            out.extend_from_slice(template.as_bytes());
        }
        if count == 0 || self.size == 0 {
            return;
        }
        let mut columns = Columns { data: &data[..count * self.size], size: self.size, at: 0, vertices: &mut out[first..], cp_regs, mem, footprint };

        let own_matrix = std::iter::once(self.position_matrix).chain(self.texture_matrix);
        for (i, _) in own_matrix.enumerate().filter(|(_, own)| *own) {
            columns.direct(1, |b, v| v[MATRIX + i] = b[0] & 0x3F);
        }
        columns.numbers(&self.position, POSITION);
        if self.normal_three_indices && self.normal.desc >= 2 {
            // Three indices: the k-th picks vector k of its own array element.
            for k in 0..3 {
                columns.vector_of_three(&self.normal, k, NORMAL + 12 * k);
            }
        } else {
            columns.numbers(&self.normal, NORMAL);
        }
        for (i, color) in self.colors.iter().enumerate() {
            columns.color(color, COLOR + 4 * i);
        }
        for (i, texcoord) in self.texcoords.iter().enumerate() {
            columns.numbers(texcoord, TEXCOORD + 8 * i);
        }
    }
}

/// The vertices of a draw being decoded, an attribute at a time: each call takes the next one of
/// the stream and puts it in all of them.
struct Columns<'a> {
    data: &'a [u8],
    /// Bytes per vertex in the stream, and where in them the next attribute is.
    size: usize,
    at: usize,
    vertices: &'a mut [u8],
    cp_regs: &'a [u32; 256],
    mem: Mem,
    footprint: &'a mut Footprint,
}

impl Columns<'_> {
    /// Gives `put` the `len` bytes each vertex has in the stream.
    #[inline(always)]
    fn direct(&mut self, len: usize, put: impl Fn(&[u8], &mut [u8; VERTEX_SIZE])) {
        let at = self.at;
        for (from, v) in self.data.chunks_exact(self.size).zip(self.vertices.as_chunks_mut().0) {
            put(&from[at..at + len], v);
        }
        self.at += len;
    }

    /// Gives `put` the `len` bytes of the element of `attr` each vertex has, from the stream or from
    /// the attribute's array in memory, where what is not RAM reads as zeros.
    #[inline(always)]
    fn each(&mut self, attr: &Attr, len: usize, put: impl Fn(&[u8], &mut [u8; VERTEX_SIZE])) {
        match attr.desc {
            0 => {}
            1 => self.direct(len, put),
            2 => self.indexed::<1>(attr, len, |b| u32::from(b[0]), put),
            _ => self.indexed::<2>(attr, len, |b| u32::from(u16::from_be_bytes(*b)), put),
        }
    }

    #[inline(always)]
    fn indexed<const N: usize>(&mut self, attr: &Attr, len: usize, index: impl Fn(&[u8; N]) -> u32, put: impl Fn(&[u8], &mut [u8; VERTEX_SIZE])) {
        let at = self.at;
        self.at += N;
        let index = |from: &[u8]| index(from[at..].first_chunk().unwrap());
        let base = self.cp_regs[cp::ARRAY_BASE + attr.array] & 0x3FFF_FFFF;
        let stride = self.cp_regs[cp::ARRAY_STRIDE + attr.array] & 0xFF;
        let (lowest, highest) = self.data.chunks_exact(self.size).map(index).fold((u32::MAX, 0), |(low, high), i| (low.min(i), high.max(i)));
        let (from, last) = (base + lowest * stride, base + highest * stride);
        self.footprint.note(attr.array, from, len as u32);
        self.footprint.note(attr.array, last, len as u32);
        let vertices = self.data.chunks_exact(self.size).map(index).zip(self.vertices.as_chunks_mut().0);
        if let Some(array) = self.mem.bytes(from, last - from + len as u32) {
            for (i, v) in vertices {
                put(&array[((i - lowest) * stride) as usize..][..len], v);
            }
            return;
        }
        for (i, v) in vertices {
            let element = self.mem.bytes(base + i * stride, len as u32);
            self.footprint.outside |= element.is_none();
            put(element.unwrap_or(&[0; 64][..len]), v);
        }
    }

    /// The numbers of `attr`, to `to` in each vertex.
    fn numbers(&mut self, attr: &Attr, to: usize) {
        match attr.count {
            1 => self.numbers_of::<1>(attr, attr.element_size(false), 0, to),
            2 => self.numbers_of::<2>(attr, attr.element_size(false), 0, to),
            3 => self.numbers_of::<3>(attr, attr.element_size(false), 0, to),
            _ => self.numbers_of::<9>(attr, attr.element_size(false), 0, to),
        }
    }

    /// Vector `k` of the three an element of `attr` has, to `to` in each vertex.
    fn vector_of_three(&mut self, attr: &Attr, k: usize, to: usize) {
        self.numbers_of::<3>(attr, 9 * component_size(attr.format), 3 * k * component_size(attr.format), to);
    }

    /// `N` numbers, `skip` bytes into elements of `len`.
    #[inline(always)]
    fn numbers_of<const N: usize>(&mut self, attr: &Attr, len: usize, skip: usize, to: usize) {
        let scale = attr.scale;
        match attr.format {
            0 => self.each(attr, len, |b, v| put_numbers::<1, N>(&b[skip..], &mut v[to..], |x| f32::from(x[0]) * scale)),
            1 => self.each(attr, len, |b, v| put_numbers::<1, N>(&b[skip..], &mut v[to..], |x| f32::from(x[0].cast_signed()) * scale)),
            2 => self.each(attr, len, |b, v| put_numbers::<2, N>(&b[skip..], &mut v[to..], |x| f32::from(u16::from_be_bytes(x)) * scale)),
            3 => self.each(attr, len, |b, v| put_numbers::<2, N>(&b[skip..], &mut v[to..], |x| f32::from(i16::from_be_bytes(x)) * scale)),
            _ => self.each(attr, len, |b, v| put_numbers::<4, N>(&b[skip..], &mut v[to..], f32::from_be_bytes)),
        }
    }

    /// The colour of `attr`, to `to` in each vertex.
    fn color(&mut self, attr: &Attr, to: usize) {
        let format = attr.format;
        self.each(attr, attr.element_size(true), |b, v| v[to..to + 4].copy_from_slice(&read_color(b, format)));
    }
}

/// `N` numbers of `SIZE` bytes each from the start of `from`, as floats at the start of `to`.
#[inline(always)]
fn put_numbers<const SIZE: usize, const N: usize>(from: &[u8], to: &mut [u8], number: impl Fn([u8; SIZE]) -> f32) {
    let (from, to) = (&from.as_chunks::<SIZE>().0[..N], &mut to.as_chunks_mut::<4>().0[..N]);
    for (from, to) in from.iter().zip(to) {
        *to = number(*from).to_ne_bytes();
    }
}

/// The topology of primitive `kind` (bits 3–5 of the draw command).
pub fn primitive_topology(kind: u8) -> Topology {
    match kind {
        0..=4 => Topology::Triangles,
        5 | 6 => Topology::Lines,
        _ => Topology::Points,
    }
}

/// How many indices [`primitive`] makes for `count` vertices of primitive `kind`.
pub fn index_count(kind: u8, count: u32) -> u32 {
    match kind {
        0 | 1 => count / 4 * 6,
        2 => count / 3 * 3,
        3 | 4 => count.saturating_sub(2) * 3,
        5 => count / 2 * 6,
        6 => count.saturating_sub(1) * 6,
        _ => count * 6,
    }
}

/// The texture coordinate sets (a bit each) that stay between 0 and 1 in all of `vertices` (in the
/// [`Vertex`] layout): whatever draws them shows one copy of a texture at most, not a repeated one.
pub fn coordinates_within_one(vertices: &[u8]) -> u8 {
    const SLACK: f32 = 1.0 / 512.0;
    let first = std::mem::offset_of!(Vertex, texcoord);
    let mut outside = 0u8;
    for v in vertices.chunks_exact(VERTEX_SIZE) {
        for set in 0..8 {
            let at = first + 8 * set;
            let inside = |at: usize| {
                let t = f32::from_ne_bytes([v[at], v[at + 1], v[at + 2], v[at + 3]]);
                (-SLACK..=1.0 + SLACK).contains(&t)
            };
            outside |= u8::from(!(inside(at) & inside(at + 4))) << set;
        }
        if outside == 0xFF {
            break;
        }
    }
    !outside
}

/// Makes the `count` vertices just decoded, the last in `vertices` and the first of them vertex
/// `base`, a list of triangles for primitive `kind` (bits 3–5 of the draw command): appends
/// its indices to `out`, and returns the topology the renderer draws it as.
///
/// The hardware draws a line as a rectangle as wide as the line width register says and a point
/// as a square of the point size, both set in sixths of a pixel, so neither is a line or a
/// point to the host. Their corners are made here, as copies of the vertices, and moved apart
/// on screen by the vertex shader, which alone knows where they land:
///
/// - a segment from A to B becomes the vertices A, B, A, B, A and the triangles 0 1 2 and
///   2 1 3. The first A and B are the side the line is widened from (corner 0), the second the
///   side it is widened to (corner 1), which takes the texture offset; every one of the four is
///   followed by the segment's other end, which the shader reads to tell which way the line
///   runs, and the fifth is there only to follow the fourth.
/// - a point becomes four copies, corners 0 to 3: bit 0 is the right half, bit 1 the bottom.
pub fn primitive(kind: u8, base: u32, count: u32, vertices: &mut Vec<u8>, out: &mut Vec<u32>) -> Topology {
    debug_assert_eq!(vertices.len(), (base + count) as usize * VERTEX_SIZE);
    // (primitives, vertices each is made from, how far apart they start, vertices each becomes)
    let (primitives, step, corners, topology): (u32, u32, &[(u32, u8)], Topology) = match kind {
        // A list takes its vertices two by two; a strip joins each to the next.
        5 => (count / 2, 2, &[(0, 0), (1, 0), (0, 1), (1, 1), (0, 0)], Topology::Lines),
        6 => (count.saturating_sub(1), 1, &[(0, 0), (1, 0), (0, 1), (1, 1), (0, 0)], Topology::Lines),
        7 => (count, 1, &[(0, 0), (0, 1), (0, 2), (0, 3)], Topology::Points),
        _ => return primitive_indices(kind, base, count, out),
    };
    let start = base as usize * VERTEX_SIZE;
    let each = corners.len();
    vertices.resize(start + primitives as usize * each * VERTEX_SIZE, 0);
    // From the last to the first, so that none is written over before it is read: each lands
    // at or after the vertices it is made from.
    for n in (0..primitives as usize).rev() {
        let from = start + n * step as usize * VERTEX_SIZE;
        let mut ends = [[0u8; VERTEX_SIZE]; 2];
        ends[0].copy_from_slice(&vertices[from..from + VERTEX_SIZE]);
        if corners.iter().any(|&(end, _)| end == 1) {
            ends[1].copy_from_slice(&vertices[from + VERTEX_SIZE..from + 2 * VERTEX_SIZE]);
        }
        for (i, &(end, corner)) in corners.iter().enumerate() {
            let to = start + (n * each + i) * VERTEX_SIZE;
            vertices[to..to + VERTEX_SIZE].copy_from_slice(&ends[end as usize]);
            vertices[to + CORNER] = corner;
        }
    }
    for n in 0..primitives {
        let first = base + n * each as u32;
        out.extend([first, first + 1, first + 2, first + 2, first + 1, first + 3]);
    }
    topology
}

/// The indices of `count` vertices starting at `base` drawn as the triangles of primitive
/// `kind` (quads, triangles, strips and fans), appended to `out`.
fn primitive_indices(kind: u8, base: u32, count: u32, out: &mut Vec<u32>) -> Topology {
    match kind {
        // Quads (both encodings).
        0 | 1 => {
            for q in 0..count / 4 {
                let v = base + 4 * q;
                out.extend([v, v + 1, v + 2, v, v + 2, v + 3]);
            }
            Topology::Triangles
        }
        2 => {
            out.extend(base..base + count / 3 * 3);
            Topology::Triangles
        }
        3 => {
            for i in 0..count.saturating_sub(2) {
                let v = base + i;
                if i % 2 == 0 {
                    out.extend([v, v + 1, v + 2]);
                } else {
                    out.extend([v + 1, v, v + 2]);
                }
            }
            Topology::Triangles
        }
        4 => {
            for i in 1..count.saturating_sub(1) {
                out.extend([base, base + i, base + i + 1]);
            }
            Topology::Triangles
        }
        // Lines and points are [`primitive`]'s.
        _ => Topology::Triangles,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vertices(bytes: &[u8]) -> Vec<Vertex> {
        bytes
            .chunks(VERTEX_SIZE)
            .map(|c| unsafe { std::ptr::read_unaligned(c.as_ptr().cast::<Vertex>()) })
            .collect()
    }

    #[test]
    fn direct_attributes_decode() {
        let mut cp = [0u32; 256];
        // Position matrix index, direct xyz s16 with 4 fraction bits, direct RGBA8 colour,
        // direct st u8 texture coordinate with 7 fraction bits.
        cp[cp::VCD_LOW] = 1 | 1 << 9 | 1 << 13;
        cp[cp::VCD_HIGH] = 1;
        cp[cp::VAT_A] = 1 | 3 << 1 | 4 << 4 | 5 << 14 | 1 << 21 | 7 << 25 | 1 << 30;
        let loader = Loader::new(&cp, 0);
        assert_eq!(loader.size, 1 + 6 + 4 + 2);
        let data = [6u8, 0x00, 0x10, 0xFF, 0xE0, 0x00, 0x08, 1, 2, 3, 4, 128, 64];
        let mut out = Vec::new();
        loader.decode(&data, 1, &cp, Mem::new(), &mut out, &mut Footprint::default());
        let v = vertices(&out)[0];
        assert_eq!(v.matrix[0], 6);
        assert_eq!(v.position, [1.0, -2.0, 0.5]);
        assert_eq!(v.color[0], [1, 2, 3, 4]);
        assert_eq!(v.color[1], [255; 4]);
        assert_eq!(v.texcoord[0], [1.0, 0.5]);
    }

    #[test]
    fn indexed_attributes_read_arrays() {
        let mem = Mem::new();
        let mut cp = [0u32; 256];
        cp[cp::VCD_LOW] = 2 << 9; // 8-bit position index
        cp[cp::VAT_A] = 1 | 4 << 1; // xyz f32
        cp[cp::ARRAY_BASE] = 0x0000_2000;
        cp[cp::ARRAY_STRIDE] = 12;
        let mut array = Vec::new();
        for f in [0.0f32, 0.0, 0.0, 1.0, 2.0, 3.0] {
            array.extend(f.to_be_bytes());
        }
        mem.write_bytes(0x8000_2000, &array);
        let loader = Loader::new(&cp, 0);
        let mut out = Vec::new();
        loader.decode(&[1], 1, &cp, mem, &mut out, &mut Footprint::default());
        assert_eq!(vertices(&out)[0].position, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn components_are_read_in_every_format() {
        fn read<const SIZE: usize>(from: &[u8], number: impl Fn([u8; SIZE]) -> f32) -> [f32; 2] {
            let mut to = [0; 8];
            put_numbers::<SIZE, 2>(from, &mut to, number);
            std::array::from_fn(|i| f32::from_ne_bytes(to[4 * i..][..4].try_into().unwrap()))
        }
        assert_eq!(read(&[0x3F, 0x80, 0, 0, 0xC0, 0, 0, 0], f32::from_be_bytes), [1.0, -2.0]);
        // The scaled ones, as a draw has them: two texture coordinates of each format, with one or two bits of fraction.
        let mut cp = [0u32; 256];
        for (format, shift, data, expected) in [
            (0, 1, &[200u8, 56][..], [100.0, 28.0]),
            (1, 1, &[200, 56], [-28.0, 28.0]),
            (2, 2, &[0x01, 0x00, 0xFF, 0xFE], [64.0, 16383.5]),
            (3, 2, &[0x01, 0x00, 0xFF, 0xFE], [64.0, -0.5]),
            (4, 2, &[0x3F, 0x80, 0, 0, 0xC0, 0, 0, 0], [1.0, -2.0]),
        ] {
            cp[cp::VCD_HIGH] = 1;
            cp[cp::VAT_A] = 1 << 21 | format << 22 | shift << 25 | 1 << 30;
            let mut out = Vec::new();
            Loader::new(&cp, 0).decode(data, 1, &cp, Mem::new(), &mut out, &mut Footprint::default());
            assert_eq!(vertices(&out)[0].texcoord[0], expected, "format {format}");
        }
    }

    #[test]
    fn a_normal_with_three_indices_takes_a_vector_of_each() {
        let mem = Mem::new();
        let mut cp = [0u32; 256];
        // A normal, a binormal and a tangent of signed bytes, by three 8-bit indices, and a direct byte pair after them.
        cp[cp::VCD_LOW] = 2 << 11;
        cp[cp::VCD_HIGH] = 1;
        cp[cp::VAT_A] = 1 << 9 | 1 << 10 | 1 << 21 | 1 << 30 | 1 << 31;
        cp[cp::ARRAY_BASE + 1] = 0x3000;
        cp[cp::ARRAY_STRIDE + 1] = 9;
        mem.write_bytes(0x8000_3000, &std::array::from_fn::<u8, 27, _>(|i| i as u8));
        let loader = Loader::new(&cp, 0);
        assert_eq!(loader.size, 5);
        let (mut out, mut footprint) = (Vec::new(), Footprint::default());
        loader.decode(&[2, 0, 1, 3, 4, 0, 0, 0, 5, 6], 2, &cp, mem, &mut out, &mut footprint);
        let vs = vertices(&out);
        let of = |from: u8| [from, from + 1, from + 2].map(|x| f32::from(x) / 64.0);
        assert_eq!((vs[0].normal, vs[0].binormal, vs[0].tangent), (of(18), of(3), of(15)));
        assert_eq!((vs[1].normal, vs[1].binormal, vs[1].tangent), (of(0), of(3), of(6)));
        assert_eq!((vs[0].texcoord[0], vs[1].texcoord[0]), ([3.0, 4.0], [5.0, 6.0]));
        assert_eq!(footprint.used().collect::<Vec<_>>(), [(1, 0x3000, 0x3000 + 27)]);
        assert!(!footprint.outside);
    }

    #[test]
    fn what_is_indexed_outside_memory_reads_as_zeros_and_the_rest_as_it_is() {
        let mem = Mem::new();
        let mut cp = [0u32; 256];
        cp[cp::VCD_LOW] = 3 << 9 | 2 << 13; // 16-bit position index, 8-bit colour index
        cp[cp::VAT_A] = 1 | 4 << 1 | 5 << 14;
        // Two positions fit before the end of memory.
        let end = wii_runtime::mem::MEM1_SIZE;
        cp[cp::ARRAY_BASE] = end - 24;
        cp[cp::ARRAY_STRIDE] = 12;
        cp[cp::ARRAY_BASE + 2] = 0x4000;
        cp[cp::ARRAY_STRIDE + 2] = 4;
        for (i, f) in [1.0f32, 2.0, 3.0, 4.0, 5.0, 6.0].into_iter().enumerate() {
            mem.w32(0x8000_0000 + end - 24 + 4 * i as u32, f.to_bits());
        }
        mem.write_bytes(0x8000_4000, &[1, 2, 3, 4]);
        let (mut out, mut footprint) = (Vec::new(), Footprint::default());
        Loader::new(&cp, 0).decode(&[0, 2, 0, 0, 1, 0], 2, &cp, mem, &mut out, &mut footprint);
        let vs = vertices(&out);
        assert_eq!((vs[0].position, vs[1].position), ([0.0; 3], [4.0, 5.0, 6.0]));
        assert_eq!((vs[0].color, vs[1].color[0]), ([[1, 2, 3, 4], [255; 4]], [1, 2, 3, 4]));
        assert!(footprint.outside);
    }

    #[test]
    fn coordinate_sets_within_one_are_told_from_those_that_leave_it() {
        let mut vs = vec![Vertex::default(); 3];
        // Set 1 reaches a little past 1 (within the slack), set 2 goes to 2, set 3 below 0, set 4 is not a number.
        vs[0].texcoord[1] = [1.001, 0.5];
        vs[1].texcoord[2] = [0.5, 2.0];
        vs[2].texcoord[3] = [-0.01, 0.0];
        vs[2].texcoord[4] = [f32::NAN, 0.0];
        let bytes: Vec<u8> = vs.iter().flat_map(|v| v.as_bytes().to_vec()).collect();
        assert_eq!(coordinates_within_one(&bytes), 0b1110_0011);
        assert_eq!(coordinates_within_one(&bytes[..VERTEX_SIZE]), 0xFF);
        assert_eq!(coordinates_within_one(&[]), 0xFF);
    }

    #[test]
    fn index_counts_match_the_indices() {
        for kind in 0..8 {
            for count in 0..20 {
                let mut out = Vec::new();
                // Two vertices before these, as a draw later in a frame has.
                let mut vertices = vec![0u8; (2 + count as usize) * VERTEX_SIZE];
                let topology = primitive(kind, 2, count, &mut vertices, &mut out);
                assert_eq!((out.len() as u32, topology), (index_count(kind, count), primitive_topology(kind)), "kind {kind} count {count}");
                assert_eq!(vertices.len() % VERTEX_SIZE, 0);
                let made = (vertices.len() / VERTEX_SIZE) as u32;
                assert!(out.iter().all(|&i| (2..made).contains(&i)), "kind {kind} count {count}: an index outside the draw's vertices");
            }
        }
    }

    /// `count` vertices at x = 1, 2, 3, ... with the second texture matrix index set, as a draw decodes them.
    fn numbered(count: u32) -> Vec<u8> {
        (1..=count)
            .flat_map(|n| {
                let mut v = Vertex { position: [n as f32, 0.0, 0.0], ..Vertex::default() };
                v.matrix[8] = 7;
                v.as_bytes().to_vec()
            })
            .collect()
    }

    /// (x, corner) of every vertex.
    fn corners(bytes: &[u8]) -> Vec<(u32, u8)> {
        vertices(bytes).iter().map(|v| (v.position[0] as u32, v.matrix[9])).collect()
    }

    #[test]
    fn lines_become_rectangles_whose_corners_are_followed_by_the_other_end() {
        // A list: two segments, 1–2 and 3–4 (a fifth vertex has no partner and is dropped).
        let mut v = numbered(5);
        let mut out = Vec::new();
        assert_eq!(primitive(5, 0, 5, &mut v, &mut out), Topology::Lines);
        assert_eq!(corners(&v), [(1, 0), (2, 0), (1, 1), (2, 1), (1, 0), (3, 0), (4, 0), (3, 1), (4, 1), (3, 0)]);
        assert_eq!(out, [0, 1, 2, 2, 1, 3, 5, 6, 7, 7, 6, 8]);
        // The rest of a vertex is carried over.
        assert!(vertices(&v).iter().all(|v| v.matrix[8] == 7));
        // Every corner a triangle uses is followed by the segment's other end.
        let c = corners(&v);
        for &i in &out {
            let (this, next) = (c[i as usize].0, c[i as usize + 1].0);
            assert!(this != next && (this + 1) / 2 == (next + 1) / 2, "corner {i}: {this} then {next}");
        }
        // A strip: three segments, each from the end of the one before; after other vertices.
        let mut v = [numbered(1), numbered(4)].concat();
        out.clear();
        assert_eq!(primitive(6, 1, 4, &mut v, &mut out), Topology::Lines);
        assert_eq!(corners(&v)[1..], [(1, 0), (2, 0), (1, 1), (2, 1), (1, 0), (2, 0), (3, 0), (2, 1), (3, 1), (2, 0), (3, 0), (4, 0), (3, 1), (4, 1), (3, 0)]);
        assert_eq!(out[..6], [1, 2, 3, 3, 2, 4]);
        assert_eq!(out[12..], [11, 12, 13, 13, 12, 14]);
        // One vertex is no line.
        let mut v = numbered(1);
        out.clear();
        primitive(6, 0, 1, &mut v, &mut out);
        assert!(v.is_empty() && out.is_empty());
    }

    #[test]
    fn points_become_squares() {
        let mut v = numbered(2);
        let mut out = Vec::new();
        assert_eq!(primitive(7, 0, 2, &mut v, &mut out), Topology::Points);
        assert_eq!(corners(&v), [(1, 0), (1, 1), (1, 2), (1, 3), (2, 0), (2, 1), (2, 2), (2, 3)]);
        assert_eq!(out, [0, 1, 2, 2, 1, 3, 4, 5, 6, 6, 5, 7]);
    }

    #[test]
    fn coordinates_that_leave_one_copy_are_told() {
        let vertex = |s: f32, t: f32| {
            let mut v = Vertex::default();
            v.texcoord[0] = [s, t];
            v.texcoord[1] = [s * 2.0, t];
            v.as_bytes().to_vec()
        };
        let quad = [vertex(0.0, 0.0), vertex(1.0, 0.0), vertex(1.0, 1.0)].concat();
        assert_eq!(coordinates_within_one(&quad), 0b1111_1101);
        let beyond = [vertex(0.0, 0.0), vertex(0.2, -0.5)].concat();
        assert_eq!(coordinates_within_one(&beyond), 0b1111_1100);
    }

    #[test]
    fn primitives_become_lists() {
        let mut out = Vec::new();
        assert_eq!(primitive_indices(0, 10, 4, &mut out), Topology::Triangles);
        assert_eq!(out, [10, 11, 12, 10, 12, 13]);
        out.clear();
        primitive_indices(3, 0, 5, &mut out);
        assert_eq!(out, [0, 1, 2, 2, 1, 3, 2, 3, 4]);
        out.clear();
        primitive_indices(4, 0, 4, &mut out);
        assert_eq!(out, [0, 1, 2, 0, 2, 3]);
    }
}
