import { ActionIcon, Tooltip } from "@mantine/core";
import { IconStar } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { useIntl } from "react-intl";

export const HIGHLIGHT_COOLDOWN_MS = 10000;

type HighlightButtonProps = {
    onHighlight: () => void;
    disabled?: boolean;
};

export function HighlightButton({ onHighlight, disabled = false }: HighlightButtonProps) {
    const intl = useIntl();
    const [readyAt, setReadyAt] = useState(0);
    const [now, setNow] = useState(Date.now());

    const coolingDown = now < readyAt;

    useEffect(() => {
        if (!coolingDown) return;
        const interval = setInterval(() => setNow(Date.now()), 250);
        return () => clearInterval(interval);
    }, [coolingDown]);

    function highlight() {
        if (disabled || Date.now() < readyAt) return;
        onHighlight();
        const time = Date.now();
        setNow(time);
        setReadyAt(time + HIGHLIGHT_COOLDOWN_MS);
    }

    const seconds = Math.max(1, Math.ceil((readyAt - now) / 1000));

    const label = coolingDown
        ? intl.formatMessage(
              {
                  defaultMessage: "Highlighted! You can add another highlight in {seconds}s.",
                  description: "Tooltip on the highlight button while it is on cooldown after marking a highlight",
              },
              { seconds },
          )
        : intl.formatMessage({
              defaultMessage:
                  "Highlight this moment. It gets marked in the replay file so anyone watching the replay can jump straight to it. You can add one highlight every 10 seconds.",
              description: "Tooltip explaining the button that marks the current moment as a highlight in the replay",
          });

    return (
        <Tooltip label={label} multiline w={260} position="bottom" withArrow openDelay={150}>
            <ActionIcon
                size={36}
                color="yellow"
                variant={coolingDown ? "light" : "filled"}
                onClick={highlight}
                disabled={disabled}
                data-disabled={coolingDown || undefined}
                aria-label={intl.formatMessage({
                    defaultMessage: "Highlight this moment",
                    description: "Accessible label for the button that marks a highlight in the replay",
                })}
            >
                {coolingDown ? <strong>{seconds}</strong> : <IconStar size={20} stroke={2.4} />}
            </ActionIcon>
        </Tooltip>
    );
}
