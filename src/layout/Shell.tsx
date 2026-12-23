import { ErrorBoundary } from "./ErrorBoundary";
import { BusyIndicator } from "./Loading";
import { Sidebar } from "./Sidebar";
import { TabBar } from "./TabBar";
import { useApp } from "../stores/app";
import { NewGame } from "../screens/NewGame";
import { PlayScreen } from "../screens/PlayScreen";
import { AnalysisScreen } from "../screens/AnalysisScreen";
import { EnginesScreen } from "../screens/EnginesScreen";
import { SettingsScreen } from "../screens/SettingsScreen";
import { PuzzlesScreen } from "../screens/PuzzlesScreen";
import { ProgressScreen } from "../screens/ProgressScreen";
import { DatabaseScreen } from "../screens/DatabaseScreen";
import { OpeningsScreen } from "../screens/OpeningsScreen";
import { BooksScreen } from "../screens/BooksScreen";
import { MastersScreen } from "../screens/MastersScreen";
import { StudyScreen } from "../screens/StudyScreen";
import { Welcome } from "../home/Welcome";
import { PremiumGate } from "../premium/PremiumGate";

function Boards() {
  const { tabs, activeTabId } = useApp();
  const tab = tabs.find((t) => t.id === activeTabId);
  if (!tab) return <Welcome />;
  switch (tab.kind) {
    case "new-game":
      return <NewGame key={tab.id} tabId={tab.id} />;
    case "play":
      return <PlayScreen key={tab.id} sessionId={tab.sessionId} />;
    case "analysis":
      return <AnalysisScreen key={tab.id} analysisId={tab.analysisId} tabId={tab.id} />;
  }
}

export function Shell() {
  const section = useApp((s) => s.section);
  const activeTabId = useApp((s) => s.activeTabId);
  // A new screen (or board tab) gets a fresh boundary, so an error on one
  // screen doesn't stay up after switching to another.
  const screen = section === "boards" ? `boards:${activeTabId ?? "welcome"}` : section;
  return (
    <div className="app">
      <Sidebar />
      <main className="main">
        <TabBar />
        <div className="content">
          <ErrorBoundary key={screen} name={screen}>
            {section === "boards" && <Boards />}
            {section === "engines" && <EnginesScreen />}
            {section === "settings" && <SettingsScreen />}
            {section === "database" && <DatabaseScreen />}
            {section === "openings" && <OpeningsScreen />}
            {section === "masters" && <MastersScreen />}
            {section === "books" && (
              <PremiumGate feature="books">
                <BooksScreen />
              </PremiumGate>
            )}
            {section === "study" && (
              <PremiumGate feature="study">
                <StudyScreen />
              </PremiumGate>
            )}
            {section === "puzzles" && <PuzzlesScreen />}
            {section === "progress" && <ProgressScreen />}
          </ErrorBoundary>
        </div>
      </main>
      <BusyIndicator />
    </div>
  );
}
