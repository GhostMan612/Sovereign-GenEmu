//! YM7101 VDP scanline-by-scanline raster renderer (`Blueprint 03`, `WO-005`).

use super::registers::{cram_to_rgba, Brightness};
use super::Vdp;

#[derive(Clone, Copy, Default)]
struct LayerPixel {
    color: u8,
    priority: bool,
    opaque: bool,
}

#[derive(Clone, Copy)]
struct SpriteLineEntry {
    x_raw: u16,
    y_pos: i32,
    w_tiles: usize,
    h_tiles: usize,
    attr: u16,
}

impl Vdp {
    #[inline]
    fn vram_u16(&self, addr: usize) -> u16 {
        let a = addr & 0xFFFE;
        u16::from_be_bytes([self.vram[a], self.vram[a | 1]])
    }

    #[inline]
    fn sample_tile_pixel(&self, tile_index: usize, px: usize, py: usize) -> u8 {
        let offset = ((tile_index * 32) + (py * 4) + (px >> 1)) & 0xFFFF;
        let byte = self.vram[offset];
        if (px & 1) == 0 {
            byte >> 4
        } else {
            byte & 0x0F
        }
    }

    fn is_in_window(&self, x: usize, line: usize) -> bool {
        let reg11 = self.regs[0x11];
        let reg12 = self.regs[0x12];

        let h_right = (reg11 & 0x80) != 0;
        let h_pos = usize::from(reg11 & 0x1F) * 16;
        let in_h = if h_right { x >= h_pos } else { x < h_pos };

        let v_down = (reg12 & 0x80) != 0;
        let v_pos = usize::from(reg12 & 0x1F) * 8;
        let in_v = if v_down { line >= v_pos } else { line < v_pos };

        in_h || in_v
    }

    fn render_plane_line(
        &self,
        line: usize,
        width: usize,
        is_plane_a: bool,
        hscroll: usize,
        out: &mut [LayerPixel; 320],
    ) {
        let (plane_w_tiles, plane_h_tiles) = self.plane_dimensions();
        let plane_w_px = plane_w_tiles * 8;
        let plane_h_px = plane_h_tiles * 8;
        let nt_base = if is_plane_a {
            self.plane_a_base()
        } else {
            self.plane_b_base()
        };
        let win_base = self.window_base();
        let win_w_tiles = if self.is_h40() { 64 } else { 32 };
        let vscroll_2cell = self.vscroll_2cell_mode();
        let vs_plane_offset = if is_plane_a { 0 } else { 1 };

        for (x, slot) in out.iter_mut().enumerate().take(width) {
            if is_plane_a && self.is_in_window(x, line) {
                let tx = (x >> 3) & (win_w_tiles - 1);
                let ty = (line >> 3) & 31;
                let entry = self.vram_u16(win_base + ((ty * win_w_tiles + tx) * 2));
                *slot = self.decode_nametable_pixel(entry, x & 7, line & 7);
                continue;
            }

            let col2 = x >> 4;
            let vs_idx = if vscroll_2cell {
                let idx = col2 * 2 + vs_plane_offset;
                if idx < 40 {
                    idx
                } else {
                    vs_plane_offset
                }
            } else {
                vs_plane_offset
            };
            let vscroll = usize::from(self.vsram[vs_idx] & 0x03FF);

            let src_x = x.wrapping_sub(hscroll) & (plane_w_px - 1);
            let src_y = (line + vscroll) & (plane_h_px - 1);
            let tx = src_x >> 3;
            let ty = src_y >> 3;
            let entry = self.vram_u16(nt_base + ((ty * plane_w_tiles + tx) * 2));
            *slot = self.decode_nametable_pixel(entry, src_x & 7, src_y & 7);
        }
    }

    #[inline]
    fn decode_nametable_pixel(
        &self,
        entry: u16,
        px_in_tile: usize,
        py_in_tile: usize,
    ) -> LayerPixel {
        let priority = (entry & 0x8000) != 0;
        let palette = ((entry >> 13) & 3) as u8;
        let vflip = (entry & 0x1000) != 0;
        let hflip = (entry & 0x0800) != 0;
        let tile_idx = usize::from(entry & 0x07FF);

        let px = if hflip { 7 - px_in_tile } else { px_in_tile };
        let py = if vflip { 7 - py_in_tile } else { py_in_tile };
        let nibble = self.sample_tile_pixel(tile_idx, px, py);
        if nibble == 0 {
            LayerPixel {
                color: 0,
                priority,
                opaque: false,
            }
        } else {
            LayerPixel {
                color: (palette << 4) | nibble,
                priority,
                opaque: true,
            }
        }
    }

    fn render_sprites_line(&mut self, line: usize, width: usize, out: &mut [LayerPixel; 320]) {
        let is_h40 = self.is_h40();
        let max_total = if is_h40 { 80 } else { 64 };
        let max_per_line = if is_h40 { 20 } else { 16 };
        let max_dots = if is_h40 { 320 } else { 256 };
        let sat_base = self.sat_base();

        let mut entries: [SpriteLineEntry; 20] = [SpriteLineEntry {
            x_raw: 0,
            y_pos: 0,
            w_tiles: 1,
            h_tiles: 1,
            attr: 0,
        }; 20];
        let mut count = 0usize;

        let mut spr_idx = 0usize;
        for _ in 0..max_total {
            let base = (sat_base + spr_idx * 8) & 0xFFFF;
            let y_word = self.vram_u16(base);
            let y_pos = i32::from(y_word & 0x03FF) - 128;
            let size_byte = self.vram[(base + 2) & 0xFFFF];
            let link = usize::from(self.vram[(base + 3) & 0xFFFF] & 0x7F);
            let w_tiles = usize::from((size_byte >> 2) & 3) + 1;
            let h_tiles = usize::from(size_byte & 3) + 1;
            let h_px = (h_tiles * 8) as i32;

            let line_i32 = line as i32;
            if line_i32 >= y_pos && line_i32 < y_pos + h_px {
                if count >= max_per_line {
                    self.status_soverflow = true;
                    break;
                }
                let attr = self.vram_u16(base + 4);
                let x_raw = self.vram_u16(base + 6) & 0x01FF;
                entries[count] = SpriteLineEntry {
                    x_raw,
                    y_pos,
                    w_tiles,
                    h_tiles,
                    attr,
                };
                count += 1;
            }

            if link == 0 || link >= max_total {
                break;
            }
            spr_idx = link;
        }

        let mut dots_used = 0usize;
        let mut seen_nonzero_x = false;

        for spr in entries.iter().take(count) {
            if spr.x_raw == 0 {
                if seen_nonzero_x {
                    // Hardware X == 0 sprite masking halts lower-priority sprites on this scanline.
                    break;
                }
            } else {
                seen_nonzero_x = true;
            }

            let spr_w_px = spr.w_tiles * 8;
            let spr_h_px = spr.h_tiles * 8;
            let priority = (spr.attr & 0x8000) != 0;
            let palette = ((spr.attr >> 13) & 3) as u8;
            let vflip = (spr.attr & 0x1000) != 0;
            let hflip = (spr.attr & 0x0800) != 0;
            let base_tile = usize::from(spr.attr & 0x07FF);

            let local_y = (line as i32 - spr.y_pos) as usize;
            let sy = if vflip {
                spr_h_px - 1 - local_y
            } else {
                local_y
            };
            let tile_row = sy >> 3;
            let py = sy & 7;
            let screen_x0 = i32::from(spr.x_raw) - 128;

            for local_x in 0..spr_w_px {
                if dots_used >= max_dots {
                    return;
                }
                dots_used += 1;

                let sx_screen = screen_x0 + local_x as i32;
                if sx_screen < 0 || sx_screen >= width as i32 {
                    continue;
                }
                let sx = if hflip {
                    spr_w_px - 1 - local_x
                } else {
                    local_x
                };
                let tile_col = sx >> 3;
                let px = sx & 7;
                // Genesis multi-tile sprites are ordered column-major (`col * h_tiles + row`).
                let tile_idx = (base_tile + tile_col * spr.h_tiles + tile_row) & 0x07FF;
                let nibble = self.sample_tile_pixel(tile_idx, px, py);
                if nibble == 0 {
                    continue;
                }

                let dst = &mut out[sx_screen as usize];
                if dst.opaque {
                    self.status_scollision = true;
                } else {
                    dst.opaque = true;
                    dst.priority = priority;
                    dst.color = (palette << 4) | nibble;
                }
            }
        }
    }

    /// Renders one active scanline (`0..active_height`) into RGBA8888 `framebuffer` (stride `width * 4`).
    pub fn render_scanline(&mut self, line: usize, framebuffer: &mut [u8], width: usize) {
        let row_start = line * width * 4;
        if row_start + width * 4 > framebuffer.len() {
            return;
        }

        let backdrop_idx = self.backdrop_index();
        if !self.display_enabled() {
            let rgba = cram_to_rgba(self.cram[backdrop_idx], Brightness::Normal);
            for x in 0..width {
                let off = row_start + x * 4;
                framebuffer[off..off + 4].copy_from_slice(&rgba);
            }
            return;
        }

        let hscroll_off = match self.hscroll_mode() {
            0 => 0,
            1 => (line & 7) * 4,
            2 => (line & !7) * 4,
            _ => line * 4,
        };
        let hs_base = self.hscroll_base();
        let hscroll_a = usize::from(self.vram_u16(hs_base + hscroll_off) & 0x03FF);
        let hscroll_b = usize::from(self.vram_u16(hs_base + hscroll_off + 2) & 0x03FF);

        let mut plane_b = [LayerPixel::default(); 320];
        let mut plane_a = [LayerPixel::default(); 320];
        let mut sprites = [LayerPixel::default(); 320];

        self.render_plane_line(line, width, false, hscroll_b, &mut plane_b);
        self.render_plane_line(line, width, true, hscroll_a, &mut plane_a);
        self.render_sprites_line(line, width, &mut sprites);

        let sh_mode = self.shadow_highlight_enabled();
        let backdrop_color = backdrop_idx as u8;

        for x in 0..width {
            let b = plane_b[x];
            let a = plane_a[x];
            let s = sprites[x];

            // Priority stack (front to back): Spr_hi -> A/W_hi -> B_hi -> Spr_lo -> A/W_lo -> B_lo -> Backdrop
            let (mut color, mut brightness) = if !sh_mode {
                let c = if s.opaque && s.priority {
                    s.color
                } else if a.opaque && a.priority {
                    a.color
                } else if b.opaque && b.priority {
                    b.color
                } else if s.opaque {
                    s.color
                } else if a.opaque {
                    a.color
                } else if b.opaque {
                    b.color
                } else {
                    backdrop_color
                };
                (c, Brightness::Normal)
            } else {
                // Base background pixel without sprite
                let bg_color = if a.opaque && a.priority {
                    a.color
                } else if b.opaque && b.priority {
                    b.color
                } else if a.opaque {
                    a.color
                } else if b.opaque {
                    b.color
                } else {
                    backdrop_color
                };
                let bg_high = (a.opaque && a.priority) || (b.opaque && b.priority);
                let base_bright = if bg_high {
                    Brightness::Normal
                } else {
                    Brightness::Shadow
                };

                let sprite_wins = s.opaque && (s.priority || !bg_high);
                if sprite_wins {
                    match s.color {
                        0x3E => {
                            // Highlight operator sprite pixel
                            let next = match base_bright {
                                Brightness::Shadow => Brightness::Normal,
                                Brightness::Normal | Brightness::Highlight => Brightness::Highlight,
                            };
                            (bg_color, next)
                        }
                        0x3F => {
                            // Shadow operator sprite pixel
                            let next = match base_bright {
                                Brightness::Highlight => Brightness::Normal,
                                Brightness::Normal | Brightness::Shadow => Brightness::Shadow,
                            };
                            (bg_color, next)
                        }
                        0x0E | 0x1E | 0x2E => (s.color, Brightness::Normal),
                        _ => {
                            let sb = if s.priority || bg_high {
                                Brightness::Normal
                            } else {
                                Brightness::Shadow
                            };
                            (s.color, sb)
                        }
                    }
                } else {
                    (bg_color, base_bright)
                }
            };

            if usize::from(color) >= self.cram.len() {
                color = backdrop_color;
                brightness = Brightness::Normal;
            }
            let rgba = cram_to_rgba(self.cram[usize::from(color)], brightness);
            let off = row_start + x * 4;
            framebuffer[off..off + 4].copy_from_slice(&rgba);
        }
    }
}
