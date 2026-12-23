import { selectDemoOpen, useAppStore } from "@/lib/store";
import { useProfileList } from "../useProfileList";
import { AgentConnectionDialog } from "./AgentConnectionDialog";
import { ArchivingRequestDialog } from "./ArchivingRequestDialog";
import { ChangeRequestDialog } from "./ChangeRequestDialog";
import { RemovalRequestDialog } from "./RemovalRequestDialog";
import { ReplacementRequestDialog } from "./ReplacementRequestDialog";
import { useAgentConnections } from "./useAgentConnections";
import { useAgentRecordingNotice } from "./useAgentRecordingNotice";

/**
 * Shell-level mount of the agent's asks, shown over whatever view is open: an agent waiting
 * to connect (AGT-032) first, then an agent asking to remove or change a transaction the owner
 * typed, to replace four with a transfer (AGT-083, AGT-089, AGT-092), or to archive or
 * unarchive an account (AGT-111), one at a time, oldest first — and what an agent records,
 * said on every view (AGT-084).
 */
export function AgentConnectionMount() {
  const {
    request,
    removal,
    change,
    replacement,
    archiving,
    sessions,
    user,
    answer,
    answerRemoval,
    answerChange,
    answerReplacement,
    answerArchiving,
  } = useAgentConnections();
  useAgentRecordingNotice(sessions);
  const { list: profiles, error: profilesError } = useProfileList();
  // DEM-032A — while the demo is open, an AI agent's asks keep waiting: none can be answered
  // in it, and each shows again once the demo is left.
  const demoOpen = useAppStore(selectDemoOpen);

  if (demoOpen) return null;

  if (request) {
    return (
      <AgentConnectionDialog
        key={request.id}
        request={request}
        user={user}
        profiles={profiles}
        profilesError={profilesError}
        onAnswer={answer}
      />
    );
  }
  if (removal) {
    return <RemovalRequestDialog key={removal.id} request={removal} onAnswer={answerRemoval} />;
  }
  if (change) {
    return <ChangeRequestDialog key={change.id} request={change} onAnswer={answerChange} />;
  }
  if (replacement) {
    return (
      <ReplacementRequestDialog
        key={replacement.id}
        request={replacement}
        onAnswer={answerReplacement}
      />
    );
  }
  if (archiving) {
    return (
      <ArchivingRequestDialog key={archiving.id} request={archiving} onAnswer={answerArchiving} />
    );
  }
  return null;
}
