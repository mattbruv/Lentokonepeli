import { Box, Flex, Group, Kbd, Switch, TextInput } from "@mantine/core";
import { ChatMessage } from "dogfight-types/ChatMessage";
import { Team } from "dogfight-types/Team";
import { useEffect, useRef, useState } from "react";
import { useIntl } from "react-intl";
import { useSettingsContext } from "../contexts/settingsContext";
import "./Chat.css";

export enum ChatMode {
    Passive,
    MessagingGlobal,
    MessagingTeam,
}

export interface ChatMessageTimed extends ChatMessage {
    guid: string;
    isNewMessage: boolean;
    spectator?: boolean;
    like?: boolean;
}

export interface ChatGlobalProps {
    messages: ChatMessageTimed[];
    onSendMessage: (message: string, isGlobal: boolean) => void;
}

export interface ChatLocalProps extends ChatGlobalProps {
    myTeam: Team | null;
}

export function Chat({ messages, onSendMessage, myTeam }: ChatLocalProps) {
    const intl = useIntl();
    const [message, setMessage] = useState("");
    const { globalState, sendChatMessage, setGlobalState } = useSettingsContext();
    const { chatState } = globalState;
    const inputRef = useRef<HTMLInputElement>(null);

    const [showHistory, setShowHistory] = useState(false);

    useEffect(() => {
        if (chatState === ChatMode.Passive) {
            setMessage("");
        } else {
            // Set the focus to the chat input on chat load
            if (inputRef.current) {
                inputRef.current.focus();
            }
            sendChatMessage.current = () => {
                if (message.trim()) {
                    onSendMessage(message, chatState === ChatMode.MessagingGlobal);
                    setGlobalState((prev) => ({
                        ...prev,
                        chatState: ChatMode.Passive,
                    }));
                }
            };
        }
    }, [chatState, message]);

    function getChatClass(): string {
        if (globalState.chatState != ChatMode.Passive) {
            return "chat active";
        }
        return "chat passive";
    }

    let filteredMessages = messages.filter((x) => !x.private || x.team === myTeam);
    filteredMessages = showHistory ? filteredMessages : filteredMessages.slice(-5);

    const renderMessages =
        globalState.chatState === ChatMode.Passive ? filteredMessages.filter((x) => x.isNewMessage) : filteredMessages;

    return (
        <div className={getChatClass()}>
            <Flex direction={"column"} h={"100%"}>
                {globalState.chatState !== ChatMode.Passive && (
                    <Box className="new-message">
                        <TextInput
                            ref={inputRef}
                            onChange={(event) => setMessage(event.target.value)}
                            value={message}
                            placeholder={intl.formatMessage({
                                defaultMessage: "Send a message...",
                                description: "chat: new message input placeholder",
                            })}
                        />
                        <Group className="chat-hint" mt={8} justify="space-between">
                            <div>
                                <span>
                                    <Kbd>Esc</Kbd>{" "}
                                    {intl.formatMessage({
                                        defaultMessage: "to close chat",
                                        description: "message indicating 'Esc' closes the chat",
                                    })}
                                </span>
                            </div>
                            <Switch
                                color="grass"
                                styles={{ label: { color: "inherit", fontWeight: 700 } }}
                                label={intl.formatMessage({
                                    defaultMessage: "Show All Messages",
                                    description: "'show all messages' switch text",
                                })}
                                checked={showHistory}
                                onClick={(e) => setShowHistory(e.currentTarget.checked)}
                            />
                        </Group>
                    </Box>
                )}
                <Box mt={"auto"} className="all-messages">
                    {renderMessages.map((msg) => {
                        if (msg.like) {
                            return (
                                <div className="like message" key={msg.guid}>
                                    ❤️ <em>{msg.message}</em>
                                </div>
                            );
                        }
                        const msgClass = (msg.spectator || msg.private ? "private" : "global") + " message";
                        const sender = msg.spectator
                            ? intl.formatMessage(
                                  {
                                      defaultMessage: "(spectator) {name}",
                                      description:
                                          "Chat line prefix for messages sent by spectators, followed by their name",
                                  },
                                  { name: msg.sender_name ?? "" },
                              )
                            : msg.sender_name;
                        const output = sender ? sender + ": " + msg.message : msg.message;
                        return (
                            <div className={msgClass} key={msg.guid}>
                                {output.trim()}
                            </div>
                        );
                    })}
                </Box>
            </Flex>
        </div>
    );
}
