import {
    IconArrowDown,
    IconArrowLeft,
    IconArrowRight,
    IconArrowUp,
    IconBomb,
    IconCornerDownLeft,
    IconCrosshair,
    IconParachute,
    Icon as TablerIcon,
} from "@tabler/icons-react";
import { PlayerFrameKeys } from "dogfight-types/PlayerFrameKeys";
import { PlayerKeyboard } from "dogfight-types/PlayerKeyboard";
import { CSSProperties } from "react";
import { GAME_HEIGHT, VIEW_HEIGHT } from "../client/constants";
import { SETTING_DESCRIPTIONS } from "../contexts/settingsContext";
import classes from "./ReplayInputs.module.css";

type Key = keyof PlayerKeyboard;

type KeyCap = {
    key: Key;
    icon: TablerIcon;
};

const KEYS: KeyCap[] = [
    { key: "up", icon: IconArrowUp },
    { key: "left", icon: IconArrowLeft },
    { key: "down", icon: IconArrowDown },
    { key: "right", icon: IconArrowRight },
    { key: "ctrl", icon: IconCrosshair },
    { key: "shift", icon: IconBomb },
    { key: "space", icon: IconParachute },
    { key: "enter", icon: IconCornerDownLeft },
];

const style = { top: `${(GAME_HEIGHT / VIEW_HEIGHT) * 100}%` } as CSSProperties;

export function ReplayInputs({ inputs }: { inputs: PlayerFrameKeys | null }) {
    return (
        <div className={classes.inputs} style={style} data-idle={inputs ? undefined : true}>
            {KEYS.map(({ key, icon: Icon }) => (
                <span
                    key={key}
                    className={classes.key}
                    style={{ gridArea: key }}
                    data-pressed={(inputs?.held[key] && !inputs.ignored[key]) || undefined}
                    data-ignored={(inputs?.held[key] && inputs.ignored[key]) || undefined}
                    aria-label={SETTING_DESCRIPTIONS[key]}
                    title={SETTING_DESCRIPTIONS[key]}
                >
                    <Icon size={20} stroke={2.6} />
                </span>
            ))}
        </div>
    );
}
