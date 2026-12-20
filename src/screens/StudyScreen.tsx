// Study mode: the coach teaches openings, patterns, endgames and a playing style.

import { useStudy } from "../study/store";
import { StudyHome } from "../study/StudyHome";
import { OpeningCatalog } from "../study/OpeningCatalog";
import { CoursePage } from "../study/CoursePage";
import { LessonPlayer } from "../study/LessonPlayer";
import { CourseTest } from "../study/CourseTest";
import { EndgameList } from "../study/EndgameList";
import { PracticeBoard } from "../study/PracticeBoard";
import { PatternsHome } from "../study/PatternsHome";
import { PatternLesson } from "../study/PatternLesson";
import { Woodpecker } from "../study/Woodpecker";
import { FlashMemory } from "../study/FlashMemory";
import { StructureSpotting } from "../study/StructureSpotting";
import { StyleHome } from "../study/StyleHome";
import { StyleUnit } from "../study/StyleUnit";
import { StyleLesson } from "../study/StyleLesson";
import { FindPlan } from "../study/FindPlan";

export function StudyScreen() {
  const view = useStudy((s) => s.view);
  switch (view.kind) {
    case "home":
      return <StudyHome />;
    case "openings":
      return <OpeningCatalog key={view.style ?? "all"} initialStyle={view.style ?? null} />;
    case "course":
      return <CoursePage key={view.courseId} courseId={view.courseId} />;
    case "lesson":
      return <LessonPlayer key={`${view.courseId}-${view.index}-${view.watch}`} courseId={view.courseId} index={view.index} watch={view.watch} />;
    case "test":
      return <CourseTest courseId={view.courseId} />;
    case "endgames":
      return <EndgameList />;
    case "practice":
      return <PracticeBoard key={view.target.item} target={view.target} back={view.back} />;
    case "patterns":
      return <PatternsHome family={view.family} />;
    case "patternLesson":
      return <PatternLesson key={`${view.pattern}-${view.openingTags?.join()}`} pattern={view.pattern} title={view.title} openingTags={view.openingTags} back={view.back} />;
    case "patternReview":
      return <PatternLesson key="review" review pattern={null} title="Missed-pattern review" openingTags={null} back={{ kind: "patterns", family: "tactics" }} />;
    case "woodpecker":
      return <Woodpecker key={view.setId ?? "sets"} setId={view.setId} />;
    case "flash":
      return <FlashMemory />;
    case "structures":
      return <StructureSpotting key={view.focus ?? "all"} focus={view.focus} />;
    case "style":
      return <StyleHome key={view.styleId} styleId={view.styleId} />;
    case "styleUnit":
      return <StyleUnit key={`${view.styleId}-${view.unitId}`} styleId={view.styleId} unitId={view.unitId} />;
    case "styleLesson":
      return <StyleLesson key={`${view.unitId}-${view.lessonId}`} styleId={view.styleId} unitId={view.unitId} lessonId={view.lessonId} title={view.title} />;
    case "findPlan":
      return <FindPlan key={view.styleId} styleId={view.styleId} />;
  }
}
