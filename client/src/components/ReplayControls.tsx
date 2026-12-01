import {
    ActionIcon,
    Alert,
    Button,
    ComboboxItem,
    MultiSelect,
    ScrollArea,
    SegmentedControl,
    Select,
    Switch,
    Tooltip,
} from "@mantine/core";
import {
    IconAdjustments,
    IconCalendarTime,
    IconCurrentLocation,
    IconEye,
    IconGitCommit,
    IconMap,
    IconStar,
    IconZoomIn,
    IconZoomOut,
} from "@tabler/icons-react";
import { PlayerGuid } from "dogfight-types/PlayerGuid";
import { ReplayEvent } from "dogfight-types/ReplayEvent";
import { ReplayEventType } from "dogfight-types/ReplayEventType";
import { ReplaySummary } from "dogfight-types/ReplaySummary";
import { Fragment, useCallback, useMemo, useState } from "react";
import { defineMessages, useIntl } from "react-intl";
import {
    ABANDONED_PLANE_COLLISION_COLOR,
    TEAM_COLLISION_COLORS,
    TEAM_COLLISION_KINDS,
    TERRAIN_COLLISION_ALPHA,
    TERRAIN_COLLISION_COLORS,
    TERRAIN_COLLISION_KINDS,
} from "../client/collisionColors";
import { MAX_ZOOM, MIN_ZOOM } from "../client/constants";
import { ticksToHHMMSS } from "../helpers";
import { REPLAY_SPEEDS, ReplayCallbacks, ReplayInfo, ReplaySpeed } from "../hooks/useReplay";
import classes from "./ReplayControls.module.css";
import { isDefaultRules } from "../rules";
import { RuleChangesList } from "./RulesEditor";
import { ReplayTimer } from "./ReplayTimer";

type ReplayControlsProps = {
    summary: ReplaySummary;
    info: ReplayInfo;
    callbacks: ReplayCallbacks;
    events: ReplayEvent[];
    players: Record<PlayerGuid, string>;
};

const COLLISION_LEGEND = defineMessages({
    Plane: { defaultMessage: "Plane", description: "Collision legend label for planes" },
    Man: { defaultMessage: "Pilot", description: "Collision legend label for pilots who bailed out" },
    Bullet: { defaultMessage: "Bullet", description: "Collision legend label for bullets" },
    Bomb: { defaultMessage: "Bomb", description: "Collision legend label for bombs" },
    Explosion: { defaultMessage: "Explosion", description: "Collision legend label for explosions" },
    Runway: { defaultMessage: "Runway", description: "Collision legend label for runways" },
    Bunker: { defaultMessage: "Headquarters", description: "Collision legend label for team headquarters buildings" },
    Ground: { defaultMessage: "Ground", description: "Collision legend label for ground terrain" },
    Water: { defaultMessage: "Water", description: "Collision legend label for water" },
    Coast: { defaultMessage: "Coast", description: "Collision legend label for coastline terrain" },
    LandingZone: { defaultMessage: "Landing zone", description: "Collision legend label for runway landing areas" },
    AbandonedPlane: {
        defaultMessage: "Abandoned plane",
        description: "Collision legend label for planes whose pilot bailed out",
    },
    Centrals: { defaultMessage: "Centrals", description: "Collision legend column header for the Centrals team" },
    Allies: { defaultMessage: "Allies", description: "Collision legend column header for the Allies team" },
});

const EVENT_NAMES: Record<ReplayEventType["type"], string> = {
    Suicide: "💥 Suicide",
    Killed: "🔫 Killed",
    KilledBy: "💀 Killed By",
    AbandonedPlane: "🪂 Abandoned",
    Downed: "💢 Downed",
    DownedBy: "☠️ Downed By",
    ChatMessage: "💬 Chat",
    Highlight: "⭐ Highlight",
};

const HIGHLIGHT_LEAD_TICKS = 100 * 10;

export function ReplayControls({ summary, callbacks, events, players, info }: ReplayControlsProps) {
    const intl = useIntl();
    const watchPlayers: ComboboxItem[] = useMemo(() => {
        return Object.entries(players)
            .map(([guid, name]): ComboboxItem => {
                return {
                    label: name,
                    value: guid,
                };
            })
            .sort((a, b) => a.label.localeCompare(b.label, undefined, { sensitivity: "base" }));
    }, [players]);

    const [viewEvents, setViewEvents] = useState<ReplayEventType["type"][]>([]);

    function updateViewEvents(events: string[]) {
        setViewEvents(events as ReplayEventType["type"][]);
    }

    const playerEvents: ReplayEvent[] = useMemo(() => {
        return events.filter((x) => x.player === info.spectating).filter((x) => viewEvents.includes(x.event.type));
    }, [info.spectating, events, viewEvents]);

    const highlights: ReplayEvent[] = useMemo(() => events.filter((x) => x.event.type === "Highlight"), [events]);

    function jumpToHighlight(event: ReplayEvent) {
        callbacks.updateSpectating(event.player);
        callbacks.playToTick(Math.max(0, event.tick - HIGHLIGHT_LEAD_TICKS));
    }

    const eventText = useCallback(
        (event: ReplayEvent): string | null => {
            if ("data" in event.event) {
                if (event.event.type !== "ChatMessage") return " " + players[event.event.data];
                else return ": " + event.event.data.message;
            }
            return null;
        },
        [players],
    );

    const eventOptions: ComboboxItem[] = useMemo(() => {
        return Object.entries(EVENT_NAMES).map(([event_type, label]): ComboboxItem => {
            return {
                label,
                value: event_type,
            };
        });
    }, [info.spectating]);

    const recordedAt = useMemo(() => {
        if (summary.start_time_ms == null) return null;
        return intl.formatDate(new Date(summary.start_time_ms), { dateStyle: "medium", timeStyle: "short" });
    }, [summary.start_time_ms, intl]);

    return (
        <div className={classes.controls}>
            <div className={classes.meta}>
                {summary.level_name && (
                    <div className={classes.metaRow}>
                        <IconMap size={18} stroke={2.2} />
                        <span className={classes.levelName}>{summary.level_name}</span>
                    </div>
                )}
                {recordedAt && (
                    <div className={classes.metaRow}>
                        <IconCalendarTime size={18} stroke={2.2} />
                        <time dateTime={new Date(summary.start_time_ms!).toISOString()}>{recordedAt}</time>
                    </div>
                )}
                <div className={classes.metaRow}>
                    <IconGitCommit size={18} stroke={2.2} />
                    <span>
                        v{summary.build_version}
                        {summary.build_commit && (
                            <>
                                {" · "}
                                {/^[0-9a-f]{7,40}$/i.test(summary.build_commit) ? (
                                    <a
                                        className={classes.commit}
                                        href={`https://github.com/mattbruv/Lentokonepeli/commit/${summary.build_commit}`}
                                        target="_blank"
                                        rel="noreferrer"
                                    >
                                        {summary.build_commit}
                                    </a>
                                ) : (
                                    <span className={classes.commit}>{summary.build_commit}</span>
                                )}
                            </>
                        )}
                    </span>
                </div>
                {summary.rules && !isDefaultRules(summary.rules) && (
                    <Alert
                        mt={6}
                        color="yellow"
                        variant="light"
                        icon={<IconAdjustments size={20} />}
                        title={intl.formatMessage({
                            defaultMessage: "Custom game rules",
                            description: "Title of the notice in the game sidebar listing the rules the host changed",
                        })}
                    >
                        <RuleChangesList rules={summary.rules} maxHeight={200} />
                    </Alert>
                )}
            </div>
            <ReplayTimer
                info={info}
                summary={summary}
                callbacks={callbacks}
                highlightTicks={highlights.map((x) => x.tick)}
            />
            <SegmentedControl
                fullWidth
                value={`${info.speed}`}
                onChange={(value) => callbacks.setSpeed(Number(value) as ReplaySpeed)}
                data={REPLAY_SPEEDS.map((speed) => ({ value: `${speed}`, label: `${speed}×` }))}
            />
            <div className={classes.camera}>
                <Button
                    className={classes.follow}
                    variant={info.camera.free ? "default" : "filled"}
                    color="sky"
                    leftSection={<IconCurrentLocation size={18} stroke={2.2} />}
                    onClick={() => callbacks.setFreeCamera(false)}
                >
                    {info.camera.free
                        ? intl.formatMessage({
                              defaultMessage: "Snap to player",
                              description: "Replay camera button that returns the camera to the spectated player",
                          })
                        : intl.formatMessage({
                              defaultMessage: "Following player",
                              description: "Replay camera button label while the camera follows the spectated player",
                          })}
                </Button>
                <div className={classes.zoom}>
                    <ActionIcon
                        variant="default"
                        size="lg"
                        onClick={() => callbacks.stepZoom(-1)}
                        disabled={info.camera.zoom <= MIN_ZOOM + 0.001}
                        aria-label={intl.formatMessage({
                            defaultMessage: "Zoom out",
                            description: "Replay camera zoom out button",
                        })}
                    >
                        <IconZoomOut size={18} stroke={2.2} />
                    </ActionIcon>
                    <Tooltip
                        label={intl.formatMessage({
                            defaultMessage: "Reset zoom",
                            description: "Tooltip for the replay zoom level button that resets zoom to 100%",
                        })}
                    >
                        <button type="button" className={classes.zoomLevel} onClick={() => callbacks.setZoom(1)}>
                            {Math.round(info.camera.zoom * 100)}%
                        </button>
                    </Tooltip>
                    <ActionIcon
                        variant="default"
                        size="lg"
                        onClick={() => callbacks.stepZoom(1)}
                        disabled={info.camera.zoom >= MAX_ZOOM - 0.001}
                        aria-label={intl.formatMessage({
                            defaultMessage: "Zoom in",
                            description: "Replay camera zoom in button",
                        })}
                    >
                        <IconZoomIn size={18} stroke={2.2} />
                    </ActionIcon>
                </div>
            </div>
            <div className={classes.cameraHint}>
                {intl.formatMessage({
                    defaultMessage: "Drag the game to move the camera freely, scroll to zoom.",
                    description: "Hint explaining replay camera mouse controls",
                })}
            </div>
            <Tooltip
                position="left"
                withArrow
                openDelay={150}
                classNames={{ tooltip: classes.legendTooltip, arrow: classes.legendArrow }}
                label={
                    <div className={classes.legend}>
                        <span />
                        <span className={classes.legendHead}>{intl.formatMessage(COLLISION_LEGEND.Centrals)}</span>
                        <span className={classes.legendHead}>{intl.formatMessage(COLLISION_LEGEND.Allies)}</span>
                        {TEAM_COLLISION_KINDS.map((kind) => (
                            <Fragment key={kind}>
                                <span>{intl.formatMessage(COLLISION_LEGEND[kind])}</span>
                                <span
                                    className={classes.swatch}
                                    style={{ borderColor: TEAM_COLLISION_COLORS[kind].Centrals }}
                                />
                                <span
                                    className={classes.swatch}
                                    style={{ borderColor: TEAM_COLLISION_COLORS[kind].Allies }}
                                />
                            </Fragment>
                        ))}
                        <span>{intl.formatMessage(COLLISION_LEGEND.AbandonedPlane)}</span>
                        <span
                            className={`${classes.swatch} ${classes.swatchWide}`}
                            style={{ borderColor: ABANDONED_PLANE_COLLISION_COLOR }}
                        />
                        {TERRAIN_COLLISION_KINDS.map((kind) => (
                            <Fragment key={kind}>
                                <span>{intl.formatMessage(COLLISION_LEGEND[kind])}</span>
                                <span
                                    className={`${classes.swatch} ${classes.swatchWide}`}
                                    style={{
                                        borderColor: TERRAIN_COLLISION_COLORS[kind],
                                        opacity: TERRAIN_COLLISION_ALPHA,
                                    }}
                                />
                            </Fragment>
                        ))}
                    </div>
                }
            >
                <div className={classes.collisionToggle}>
                    <Switch
                        checked={info.showCollision}
                        onChange={(event) => callbacks.setShowCollision(event.currentTarget.checked)}
                        label={intl.formatMessage({
                            defaultMessage: "Show collision",
                            description: "Toggle that draws collision boxes and masks over the replay",
                        })}
                    />
                </div>
            </Tooltip>
            <div className={classes.collisionToggle}>
                <Switch
                    checked={info.showInputs}
                    onChange={(event) => callbacks.setShowInputs(event.currentTarget.checked)}
                    label={intl.formatMessage({
                        defaultMessage: "Show inputs",
                        description: "Toggle that shows the keys the spectated player is pressing during a replay",
                    })}
                    description={
                        info.showInputs
                            ? intl.formatMessage({
                                  defaultMessage:
                                      "Striped keys are held down but ignored. Keys held when control passes to a new plane or pilot only count once they are released and pressed again.",
                                  description:
                                      "Explanation under the replay input display toggle of keys drawn as held but ignored",
                              })
                            : undefined
                    }
                />
            </div>
            <hr className={classes.divider} />
            {highlights.length > 0 && (
                <div className={classes.highlights}>
                    <div className={classes.sectionTitle}>
                        <IconStar size={18} stroke={2.4} />
                        {intl.formatMessage(
                            {
                                defaultMessage: "Highlights ({count})",
                                description: "Title of the replay list of moments players marked as highlights",
                            },
                            { count: highlights.length },
                        )}
                    </div>
                    <ScrollArea.Autosize mah={240} type="auto" offsetScrollbars>
                        <ul className={classes.events}>
                            {highlights.map((event, i) => (
                                <li key={i} className={classes.event} data-past={event.tick < info.tick || undefined}>
                                    <div className={classes.eventBody}>
                                        <div className={classes.eventText}>⭐ {players[event.player] ?? "?"}</div>
                                        <div className={classes.eventTime}>{ticksToHHMMSS(event.tick)}</div>
                                    </div>
                                    <Tooltip
                                        label={intl.formatMessage({
                                            defaultMessage: "Watch from 10 seconds before this highlight",
                                            description:
                                                "Tooltip for the replay button that jumps to a highlight from the player's view",
                                        })}
                                        position="left"
                                    >
                                        <ActionIcon
                                            variant="light"
                                            color="yellow"
                                            size="md"
                                            onClick={() => jumpToHighlight(event)}
                                            aria-label={ticksToHHMMSS(event.tick)}
                                        >
                                            <IconEye size={16} stroke={2.4} />
                                        </ActionIcon>
                                    </Tooltip>
                                </li>
                            ))}
                        </ul>
                    </ScrollArea.Autosize>
                </div>
            )}
            <Select
                label="Spectating Player"
                placeholder="Pick a player..."
                value={info.spectating}
                onChange={callbacks.updateSpectating}
                data={watchPlayers}
            />
            <MultiSelect data={eventOptions} value={viewEvents} onChange={updateViewEvents} />
            {playerEvents.length > 0 && (
                <ScrollArea.Autosize mah={320} type="auto" offsetScrollbars>
                    <ul className={classes.events}>
                        {playerEvents.map((event, i) => (
                            <li key={i} className={classes.event} data-past={event.tick < info.tick || undefined}>
                                <div className={classes.eventBody}>
                                    <div className={classes.eventText}>
                                        {EVENT_NAMES[event.event.type]}
                                        {eventText(event)}
                                    </div>
                                    <div className={classes.eventTime}>{ticksToHHMMSS(event.tick)}</div>
                                </div>
                                <ActionIcon
                                    variant="light"
                                    color="sky"
                                    size="md"
                                    onClick={(_) => callbacks.playToTick(event.tick - 100 * 5)}
                                    aria-label={ticksToHHMMSS(event.tick)}
                                >
                                    <IconEye size={16} stroke={2.4} />
                                </ActionIcon>
                            </li>
                        ))}
                    </ul>
                </ScrollArea.Autosize>
            )}
        </div>
    );
}
