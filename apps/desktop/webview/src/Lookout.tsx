import * as React from "react";
import { Conversation } from "./conversation/Conversation";
import { StartSession } from "./session/StartSession";
import { useSession } from "./session/useSession";
import { SpeechModels } from "./settings/SpeechModels";
import { useSpeechModels } from "./settings/useSpeechModels";
import { useWindowView } from "./window/useWindowView";
import { WindowHeader } from "./window/WindowHeader";
import "./lookout.css";

export function Lookout() {
  const session = useSession();
  const library = useSpeechModels();
  const view = useWindowView();

  return (
    <main className={view.expanded ? "expanded" : "compact"}>
      <WindowHeader view={view} session={session} />
      {view.settings && <SpeechModels library={library} close={view.toggleSettings} />}
      {session.live ? (
        <Conversation
          key={session.live.id}
          session={session.live.id}
          asks={session.live.asks}
          local={session.local}
          canDictate={library.canDictate}
          notice={session.notice?.text ?? ""}
          expanded={view.expanded}
          showReply={!view.settings}
          fit={view.fit}
        />
      ) : (
        !view.settings && <StartSession session={session} fit={view.fit} />
      )}
    </main>
  );
}
