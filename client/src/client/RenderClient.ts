import { DebugEntity } from "dogfight-types/DebugEntity";
import { CollisionHit } from "dogfight-types/CollisionHit";
import { Viewport } from "pixi-viewport";
import * as PIXI from "pixi.js";
import { collisionColor, CONTACT_COLOR, TERRAIN_COLLISION_ALPHA } from "./collisionColors";
import { HUD_HEIGHT, SKY_COLOR, VIEW_HEIGHT, VIEW_WIDTH } from "./constants";
import { Entity } from "./entities/entity";

const SKY_Y = -500;
const MASK_BOUNDS_ALPHA = 0.4;
const TERRAIN_FILL_ALPHA = 0.25;
const INSPECT_HIGHLIGHT_COLOR = "#ffffff";
const MAX_RESOLUTION = 4;

export class RenderClient {
    // https://pixijs.download/v7.x/docs/index.html
    public app: PIXI.Application<HTMLCanvasElement>;
    public viewport: Viewport;
    public background: PIXI.TilingSprite;
    public hud: PIXI.Container | null;

    private world = new PIXI.Container();
    public debugCollision = new PIXI.Graphics();
    public debugTerrain = new PIXI.Graphics();
    public inspectHighlight = new PIXI.Graphics();

    constructor({
        background,
        containers,
        hud,
        enableMouseDragging,
    }: {
        hud: PIXI.Container | null;
        background: PIXI.TilingSprite;
        containers: PIXI.DisplayObject[];
        enableMouseDragging?: boolean;
    }) {
        this.app = new PIXI.Application<HTMLCanvasElement>({
            antialias: false,
            resolution: 1,
            backgroundColor: SKY_COLOR,
            width: VIEW_WIDTH,
            height: VIEW_HEIGHT,
        });

        this.background = background;

        this.app.stage.addChild(background);

        this.viewport = new Viewport({
            events: this.app.renderer.events,
            passiveWheel: false,
        });
        this.app.stage.addChild(this.viewport);

        this.hud = hud;

        if (hud) {
            this.app.stage.addChild(hud);
        }

        if (containers.length) {
            this.app.stage.addChild(...containers);
        }

        this.viewport.sortableChildren = true;

        if (enableMouseDragging) {
            this.viewport.drag().pinch().wheel().decelerate();
        }

        this.world.sortableChildren = true;
        this.viewport.addChild(this.world, this.debugTerrain, this.debugCollision);
        this.debugTerrain.zIndex = 998;
        this.debugCollision.zIndex = 999;
        this.viewport.addChild(this.inspectHighlight);
        this.inspectHighlight.zIndex = 1000;

        this.matchResolutionToDisplaySize();
    }

    private matchResolutionToDisplaySize() {
        const observer = new ResizeObserver(() => {
            const renderer = this.app.renderer;
            if (!renderer) {
                observer.disconnect();
                return;
            }
            const displayScale = this.app.view.clientWidth / VIEW_WIDTH;
            if (!displayScale) return;
            const resolution = Math.min(
                MAX_RESOLUTION,
                Math.max(1, Math.ceil(displayScale * window.devicePixelRatio - 0.05)),
            );
            if (resolution === renderer.resolution) return;
            renderer.resolution = resolution;
            renderer.resize(VIEW_WIDTH, VIEW_HEIGHT);
        });
        observer.observe(this.app.view);
    }

    public enableCameraControls({
        minZoom,
        maxZoom,
        onPanStart,
        onViewChanged,
    }: {
        minZoom: number;
        maxZoom: number;
        onPanStart: () => void;
        onViewChanged: () => void;
    }) {
        this.viewport.drag().pinch().wheel().decelerate().clampZoom({ minScale: minZoom, maxScale: maxZoom });
        this.viewport.cursor = "grab";
        this.viewport.on("drag-start", onPanStart);
        this.viewport.on("pinch-start", onPanStart);
        this.viewport.on("moved", onViewChanged);
        this.viewport.on("zoomed", onViewChanged);
    }

    public onPointerHover(callback: (screen: PIXI.IPointData | null) => void) {
        this.viewport.on("pointermove", (event) => {
            const { x, y } = event.global;
            callback(y < this.getGameHeight() ? { x, y } : null);
        });
        this.app.view.addEventListener("pointerleave", () => callback(null));
    }

    public onPointerDoubleClick(callback: (screen: PIXI.IPointData) => void) {
        this.app.view.addEventListener("dblclick", (event) => {
            const point = new PIXI.Point();
            this.app.renderer.events.mapPositionToPoint(point, event.clientX, event.clientY);
            if (point.y < this.getGameHeight()) callback(point);
        });
    }

    public screenToWorld(point: PIXI.IPointData): PIXI.IPointData {
        return this.viewport.toWorld(point.x, point.y);
    }

    public getCanvasScale(): number {
        return this.app.view.clientWidth / this.app.screen.width || 1;
    }

    public highlight(boxes: { x: number; y: number; width: number; height: number }[]) {
        this.inspectHighlight.clear();
        if (!boxes.length) return;
        this.inspectHighlight.lineStyle({ color: INSPECT_HIGHLIGHT_COLOR, width: 1, alignment: 1 });
        for (const { x, y, width, height } of boxes) {
            this.inspectHighlight.drawRect(x, y, width, height);
        }
        this.inspectHighlight.lineStyle({ width: 0 });
    }

    public getZoom(): number {
        return this.viewport.scale.x;
    }

    public setZoom(zoom: number) {
        this.viewport.setZoom(zoom);
    }

    private getGameHeight(): number {
        return this.app.screen.height - (this.hud ? HUD_HEIGHT : 0);
    }

    public getViewCenter(): PIXI.IPointData {
        return this.viewport.toWorld(this.app.screen.width / 2, this.getGameHeight() / 2);
    }

    public addEntity(entity: Entity<unknown>) {
        const container = entity.getContainer();
        const containers = Array.isArray(container) ? container : [container];
        this.world.addChild(...containers);
    }

    public setWorldVisible(visible: boolean) {
        this.world.visible = visible;
        this.background.visible = visible;
    }

    public removeEntity(entity: Entity<unknown>) {
        const container = entity.getContainer();
        const containers = Array.isArray(container) ? container : [container];
        this.world.removeChild(...containers);
    }

    public cameraOffsetX = 0;
    public cameraOffsetY = 0;

    public positionRelativeGameObjects(x: number, y: number) {
        const gameHeight = this.getGameHeight();
        this.cameraOffsetX = Math.trunc(this.app.screen.width / 2) - Math.round(x);
        this.cameraOffsetY = Math.trunc(gameHeight / 2) - Math.round(y);

        this.background.width = this.app.screen.width;
        this.background.height = this.background.texture.height;
        this.background.tilePosition.set(Math.trunc(this.cameraOffsetX / 6), 0);
        this.background.position.set(0, SKY_Y + Math.trunc(this.cameraOffsetY / 3));
    }

    /**
     * Center the camera view on a specific (x, y) location
     * Coordinates must be in game world space.
     */
    public centerCamera(x: number, y: number): void {
        const scale = this.getZoom();
        const x1 = x - this.app.screen.width / 2 / scale;
        const y1 = y - this.getGameHeight() / 2 / scale;

        this.viewport.moveCorner(x1, y1);
        this.positionRelativeGameObjects(x, y);
    }

    public renderDebug(debugInfo: DebugEntity[], hits: CollisionHit[] = []) {
        this.drawDebug(this.debugCollision, debugInfo);
        this.drawCollisionHits(this.debugCollision, hits);
    }

    public clearDebug() {
        this.debugTerrain.clear();
        this.debugCollision.clear();
    }

    public renderDebugTerrain(debugInfo: DebugEntity[]) {
        this.drawDebug(this.debugTerrain, debugInfo, TERRAIN_COLLISION_ALPHA);
    }

    private drawDebug(graphics: PIXI.Graphics, debugInfo: DebugEntity[], alpha = 1) {
        graphics.clear();
        this.viewport.sortChildren();

        for (const entry of debugInfo) {
            this.drawDebugEntry(graphics, entry, alpha);
        }

        graphics.lineStyle({ width: 0 });
    }

    private drawDebugEntry(graphics: PIXI.Graphics, entry: DebugEntity, alpha: number) {
        const color = collisionColor(entry);
        const { x, y, width, height } = entry.bounding_box;
        const type = entry.ent_type.type;

        if (entry.pixels) {
            graphics.lineStyle({ color, width: 1, alpha: alpha * MASK_BOUNDS_ALPHA, alignment: 0 });
            graphics.drawRect(x, y, width, height);
            graphics.lineStyle({ width: 0 });
            graphics.beginFill(color, alpha);
            for (const pixel of entry.pixels) {
                graphics.drawRect(x + pixel.x, y + pixel.y, 1, 1);
            }
            graphics.endFill();
            return;
        }

        graphics.lineStyle({ color, width: 1, alpha, alignment: 0 });

        if (type === "Runway") {
            graphics.drawRect(x, y, width, height);
            return;
        }

        const fillAlpha = type === "Ground" || type === "Water" ? alpha * TERRAIN_FILL_ALPHA : alpha;
        graphics.beginFill(color, fillAlpha);
        graphics.drawRect(x, y, width, height);
        graphics.endFill();
    }

    private drawCollisionHits(graphics: PIXI.Graphics, hits: CollisionHit[]) {
        for (const { entity, removed } of hits) {
            if (removed) this.drawOutline(graphics, entity);
        }

        graphics.beginFill(CONTACT_COLOR);
        for (const { contacts } of hits) {
            for (const point of contacts) {
                graphics.drawRect(point.x, point.y, 1, 1);
            }
        }
        graphics.endFill();
    }

    private drawOutline(graphics: PIXI.Graphics, entry: DebugEntity) {
        const color = collisionColor(entry);
        const { x, y, width, height } = entry.bounding_box;

        if (!entry.pixels) {
            graphics.lineStyle({ color, width: 1, alignment: 0 });
            graphics.drawRect(x, y, width, height);
            graphics.lineStyle({ width: 0 });
            return;
        }

        const filled = new Set(entry.pixels.map((pixel) => `${pixel.x},${pixel.y}`));
        const isEdge = (px: number, py: number) =>
            !filled.has(`${px + 1},${py}`) ||
            !filled.has(`${px - 1},${py}`) ||
            !filled.has(`${px},${py + 1}`) ||
            !filled.has(`${px},${py - 1}`);

        graphics.beginFill(color);
        for (const pixel of entry.pixels) {
            if (isEdge(pixel.x, pixel.y)) graphics.drawRect(x + pixel.x, y + pixel.y, 1, 1);
        }
        graphics.endFill();
    }
}
