import { ActionIcon, ScrollArea, SegmentedControl, Tooltip } from "@mantine/core";
import { IconEye, IconHeartFilled } from "@tabler/icons-react";
import { PlayerGuid } from "dogfight-types/PlayerGuid";
import { useMemo, useState } from "react";
import { useIntl } from "react-intl";
import { ticksToHHMMSS } from "../helpers";
import classes from "./ReplayControls.module.css";

export type LikedMoment = {
    tick: number;
    players: PlayerGuid[];
};

const MOMENT_WINDOW_TICKS = 100 * 10;
const MOMENT_LEAD_TICKS = 100 * 10;
const MAX_NAMES_SHOWN = 3;

export function groupLikedMoments(likes: { tick: number; player: PlayerGuid }[]): LikedMoment[] {
    const moments: LikedMoment[] = [];
    for (const like of [...likes].sort((a, b) => a.tick - b.tick)) {
        const last = moments[moments.length - 1];
        if (last && like.tick - last.tick <= MOMENT_WINDOW_TICKS) {
            if (!last.players.includes(like.player)) last.players.push(like.player);
        } else {
            moments.push({ tick: like.tick, players: [like.player] });
        }
    }
    return moments;
}

type ReplayLikesProps = {
    moments: LikedMoment[];
    players: Record<PlayerGuid, string>;
    currentTick: number;
    onJump: (moment: LikedMoment, tick: number) => void;
};

type SortMode = "top" | "time";

export function ReplayLikes({ moments, players, currentTick, onJump }: ReplayLikesProps) {
    const intl = useIntl();
    const [sort, setSort] = useState<SortMode>("top");

    const sorted = useMemo(
        () =>
            sort === "time"
                ? moments
                : [...moments].sort((a, b) => b.players.length - a.players.length || a.tick - b.tick),
        [moments, sort],
    );

    const totalLikes = useMemo(() => moments.reduce((sum, m) => sum + m.players.length, 0), [moments]);

    function names(moment: LikedMoment): string {
        const shown = moment.players.slice(0, MAX_NAMES_SHOWN).map((guid) => players[guid] ?? "?");
        const hidden = moment.players.length - shown.length;
        if (hidden <= 0) return shown.join(", ");
        return intl.formatMessage(
            {
                defaultMessage: "{names} +{count} more",
                description: "List of players who liked a replay moment, with the number of other players not listed",
            },
            { names: shown.join(", "), count: hidden },
        );
    }

    return (
        <div className={classes.likes}>
            <div className={classes.likesHeader}>
                <div className={classes.sectionTitle}>
                    <IconHeartFilled size={18} className={classes.heart} />
                    {intl.formatMessage(
                        {
                            defaultMessage:
                                "{moments, plural, one {# liked moment} other {# liked moments}} · {likes, plural, one {# like} other {# likes}}",
                            description: "Title of the replay list of moments players liked, with total counts",
                        },
                        { moments: moments.length, likes: totalLikes },
                    )}
                </div>
                {moments.length > 1 && (
                    <SegmentedControl
                        size="xs"
                        value={sort}
                        onChange={(value) => setSort(value as SortMode)}
                        data={[
                            {
                                value: "top",
                                label: intl.formatMessage({
                                    defaultMessage: "Top",
                                    description: "Sort option showing the replay moments with the most likes first",
                                }),
                            },
                            {
                                value: "time",
                                label: intl.formatMessage({
                                    defaultMessage: "Timeline",
                                    description:
                                        "Sort option showing the liked replay moments in the order they happened",
                                }),
                            },
                        ]}
                    />
                )}
            </div>
            <ScrollArea.Autosize mah={220} type="auto" offsetScrollbars>
                <ul className={classes.moments}>
                    {sorted.map((moment) => (
                        <li
                            key={moment.tick}
                            className={classes.moment}
                            data-past={moment.tick < currentTick || undefined}
                        >
                            <span className={classes.likeCount}>
                                <IconHeartFilled size={12} />
                                {moment.players.length}
                            </span>
                            <span className={classes.momentTime}>{ticksToHHMMSS(moment.tick)}</span>
                            <span
                                className={classes.momentNames}
                                title={moment.players.map((g) => players[g] ?? "?").join(", ")}
                            >
                                {names(moment)}
                            </span>
                            <Tooltip
                                label={intl.formatMessage({
                                    defaultMessage: "Watch from 10 seconds before this moment",
                                    description:
                                        "Tooltip for the replay button that jumps to a liked moment from the liking player's view",
                                })}
                                position="left"
                            >
                                <ActionIcon
                                    variant="light"
                                    color="cherry"
                                    size="sm"
                                    onClick={() => onJump(moment, Math.max(0, moment.tick - MOMENT_LEAD_TICKS))}
                                    aria-label={ticksToHHMMSS(moment.tick)}
                                >
                                    <IconEye size={14} stroke={2.4} />
                                </ActionIcon>
                            </Tooltip>
                        </li>
                    ))}
                </ul>
            </ScrollArea.Autosize>
        </div>
    );
}
