import { Tooltip } from "@mantine/core";
import {
  IconBook2,
  IconBooks,
  IconChartLine,
  IconCpu,
  IconCrown,
  IconDatabase,
  IconLock,
  IconMicroscope,
  IconPlayerPlay,
  IconPuzzle,
  IconSettings,
  IconSchool,
} from "@tabler/icons-react";
import type { ReactNode } from "react";
import { openAnalysis, openNewGame } from "../lib/actions";
import { shortcut } from "../lib/platform";
import { useFeature } from "../premium/store";
import { useApp, type Section } from "../stores/app";

interface NavItem {
  label: string;
  icon: ReactNode;
  active: boolean;
  onClick: () => void;
  hint: string;
  /** A Premium feature the user doesn't have right now. */
  locked?: boolean;
}

export function Sidebar() {
  const { section, tabs, activeTabId, setSection, activate } = useApp();
  const studyLocked = !useFeature("study");
  const booksLocked = !useFeature("books");
  const active = tabs.find((t) => t.id === activeTabId);
  const onBoards = section === "boards";

  const goBoards = (kind: "play" | "analysis") => {
    const match = kind === "play" ? tabs.find((t) => t.kind === "play" || t.kind === "new-game") : tabs.find((t) => t.kind === "analysis");
    if (onBoards && active && (kind === "play" ? active.kind !== "analysis" : active.kind === "analysis")) {
      // Already here: a second click opens something new.
      if (kind === "play") openNewGame();
      else openAnalysis();
      return;
    }
    if (match) activate(match.id);
    else if (kind === "play") openNewGame();
    else openAnalysis();
  };

  const screen = (s: Section) => () => setSection(s);
  const items: NavItem[] = [
    {
      label: "Play",
      icon: <IconPlayerPlay size={22} stroke={1.7} />,
      active: onBoards && active?.kind !== "analysis",
      onClick: () => goBoards("play"),
      hint: `Play Leela or Maia (${shortcut("mod", "N")})`,
    },
    {
      label: "Analyse",
      icon: <IconMicroscope size={22} stroke={1.7} />,
      active: onBoards && active?.kind === "analysis",
      onClick: () => goBoards("analysis"),
      hint: "Analysis board",
    },
    { label: "Database", icon: <IconDatabase size={22} stroke={1.7} />, active: section === "database", onClick: screen("database"), hint: "Your games" },
    { label: "Openings", icon: <IconBook2 size={22} stroke={1.7} />, active: section === "openings", onClick: screen("openings"), hint: "Opening explorer and repertoire" },
    { label: "Masters", icon: <IconCrown size={22} stroke={1.7} />, active: section === "masters", onClick: screen("masters"), hint: "Learn from famous players and their games" },
    {
      label: "Books",
      icon: <IconBooks size={22} stroke={1.7} />,
      active: section === "books",
      onClick: screen("books"),
      hint: booksLocked ? "Study chess books on the board (Premium)" : "Study chess books on the board",
      locked: booksLocked,
    },
    {
      label: "Study",
      icon: <IconSchool size={22} stroke={1.7} />,
      active: section === "study",
      onClick: screen("study"),
      hint: studyLocked ? "Learn openings, middlegames and endgames with the coach (Premium)" : "Learn openings, middlegames and endgames with the coach",
      locked: studyLocked,
    },
    { label: "Puzzles", icon: <IconPuzzle size={22} stroke={1.7} />, active: section === "puzzles", onClick: screen("puzzles"), hint: "Tactics training" },
    { label: "Progress", icon: <IconChartLine size={22} stroke={1.7} />, active: section === "progress", onClick: screen("progress"), hint: "Your improvement over time" },
    { label: "Engines", icon: <IconCpu size={22} stroke={1.7} />, active: section === "engines", onClick: screen("engines"), hint: "Engines and networks" },
  ];

  const button = (item: NavItem) => (
    <Tooltip key={item.label} label={item.hint} position="right">
      <button className="nav-item" data-active={item.active} onClick={item.onClick} aria-current={item.active ? "page" : undefined}>
        {item.icon}
        <span>
          {item.label}
          {item.locked && <IconLock size={10} stroke={2.2} style={{ marginLeft: 2, verticalAlign: "baseline" }} aria-label="Premium" />}
        </span>
      </button>
    </Tooltip>
  );

  return (
    <nav className="sidebar" aria-label="Main">
      <img className="sidebar-logo" src="/grandie-logo.jpg" alt="Grandie Chess" data-tauri-drag-region />
      {items.map(button)}
      <div className="sidebar-spacer" data-tauri-drag-region />
      {button({
        label: "Settings",
        icon: <IconSettings size={22} stroke={1.7} />,
        active: section === "settings",
        onClick: screen("settings"),
        hint: `Settings (${shortcut("mod", ",")})`,
      })}
    </nav>
  );
}
