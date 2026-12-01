// NesLang Snake Game — compiles to MOS 6502 assembly + iNES 1.0 (.nes) ROM!
// Controls:
//   D-Pad (Arrows / WASD): Steer the snake
//   Start (Enter): Restart after Game Over

tile WALL = 0x80 {
    "11111111"
    "12222221"
    "12333321"
    "12322321"
    "12322321"
    "12333321"
    "12222221"
    "11111111"
}

tile BODY = 0x81 {
    ".222222."
    "22111122"
    "21122112"
    "21222212"
    "21222212"
    "21122112"
    "22111122"
    ".222222."
}

tile HEAD = 0x82 {
    ".111111."
    "11311311"
    "11311311"
    "11111111"
    "12222221"
    "11222211"
    "11111111"
    ".111111."
}

tile APPLE = 0x83 {
    "...22..."
    "..2332.."
    ".333333."
    "33311333"
    "33333333"
    "33333333"
    ".333333."
    "..3333.."
}

palette BG0 = [0x0F, 0x2A, 0x1A, 0x16];

// Ring-buffer storing up to 64 snake segments
let snake_x: [u8; 64];
let snake_y: [u8; 64];

fn draw_arena() {
    clear_screen();
    print(1, 0, "NESLANG SNAKE  SCORE:00");
    let x: u8 = 0;
    while x < 32 {
        set_tile(x, 1, WALL);
        set_tile(x, 29, WALL);
        x = x + 1;
    }
    let y: u8 = 1;
    while y < 30 {
        set_tile(0, y, WALL);
        set_tile(31, y, WALL);
        y = y + 1;
    }
}

fn spawn_apple() {
    while 1 {
        let ax: u8 = rand() & 31;
        let ay: u8 = rand() & 31;
        if ax >= 1 && ax < 31 && ay >= 2 && ay < 29 {
            if get_tile(ax, ay) == 0x20 {
                set_tile(ax, ay, APPLE);
                return;
            }
        }
    }
}

fn main() {
    draw_arena();

    // Initial snake length = 3 at center of arena, moving right
    // dir: 0=Right, 1=Left, 2=Down, 3=Up
    let head: u8 = 2;
    let tail: u8 = 0;
    let dir: u8 = 0;
    let score: u8 = 0;
    let tick: u8 = 0;

    snake_x[0] = 14;
    snake_y[0] = 15;
    set_tile(14, 15, BODY);

    snake_x[1] = 15;
    snake_y[1] = 15;
    set_tile(15, 15, BODY);

    snake_x[2] = 16;
    snake_y[2] = 15;
    set_tile(16, 15, HEAD);

    spawn_apple();

    while 1 {
        wait_vblank();

        // Sample controller every frame (prevent 180-degree reversal)
        let p: u8 = pad();
        if (p & 1) != 0 && dir != 1 { dir = 0; }
        if (p & 2) != 0 && dir != 0 { dir = 1; }
        if (p & 4) != 0 && dir != 3 { dir = 2; }
        if (p & 8) != 0 && dir != 2 { dir = 3; }

        tick = tick + 1;
        if tick < 6 {
            continue;
        }
        tick = 0;

        let nx: u8 = snake_x[head];
        let ny: u8 = snake_y[head];
        if dir == 0 { nx = nx + 1; }
        if dir == 1 { nx = nx - 1; }
        if dir == 2 { ny = ny + 1; }
        if dir == 3 { ny = ny - 1; }

        let hit: u8 = get_tile(nx, ny);
        if hit == WALL || hit == BODY {
            beep(0xFF, 20);
            print(11, 14, "GAME OVER!");
            print(7, 16, "PRESS START...");
            while (pad() & 0x10) == 0 {
                wait_vblank();
            }
            return;
        }

        // Convert old head to body and advance head
        set_tile(snake_x[head], snake_y[head], BODY);
        head = (head + 1) & 63;
        snake_x[head] = nx;
        snake_y[head] = ny;
        set_tile(nx, ny, HEAD);

        if hit == APPLE {
            score = score + 1;
            print_u8(22, 0, score);
            beep(0x60, 6);
            spawn_apple();
        } else {
            set_tile(snake_x[tail], snake_y[tail], 0x20);
            tail = (tail + 1) & 63;
        }
    }
}
