import { ActionIcon, Tooltip } from "@mantine/core";
import { IconHeartFilled } from "@tabler/icons-react";
import { useEffect, useState } from "react";
import { useIntl } from "react-intl";

export const LIKE_COOLDOWN_MS = 15000;

type LikeButtonProps = {
    onLike: () => void;
    disabled?: boolean;
};

export function LikeButton({ onLike, disabled = false }: LikeButtonProps) {
    const intl = useIntl();
    const [readyAt, setReadyAt] = useState(0);
    const [now, setNow] = useState(Date.now());

    const coolingDown = now < readyAt;

    useEffect(() => {
        if (!coolingDown) return;
        const interval = setInterval(() => setNow(Date.now()), 250);
        return () => clearInterval(interval);
    }, [coolingDown]);

    function like() {
        if (disabled || Date.now() < readyAt) return;
        onLike();
        const time = Date.now();
        setNow(time);
        setReadyAt(time + LIKE_COOLDOWN_MS);
    }

    const seconds = Math.max(1, Math.ceil((readyAt - now) / 1000));

    const label = coolingDown
        ? intl.formatMessage(
              {
                  defaultMessage: "Liked! You can like another moment in {seconds}s.",
                  description: "Tooltip on the like button while it is on cooldown after liking a moment",
              },
              { seconds },
          )
        : intl.formatMessage({
              defaultMessage: "Like this moment to mark it as a highlight in the replay file.",
              description: "Tooltip explaining the like button that marks the current moment in chat and in the replay",
          });

    return (
        <Tooltip label={label} multiline w={260} position="bottom" withArrow openDelay={150}>
            <ActionIcon
                size={36}
                color="cherry"
                variant={coolingDown ? "light" : "filled"}
                onClick={like}
                disabled={disabled}
                data-disabled={coolingDown || undefined}
                aria-label={intl.formatMessage({
                    defaultMessage: "Like this moment",
                    description: "Accessible label for the like button that marks the current moment in the replay",
                })}
            >
                {coolingDown ? <strong>{seconds}</strong> : <IconHeartFilled size={20} />}
            </ActionIcon>
        </Tooltip>
    );
}
