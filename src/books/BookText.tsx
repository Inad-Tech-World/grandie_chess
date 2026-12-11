// A chapter's text: its moves can be clicked, the sentence being read is
// marked, and diagrams are small boards.

import { memo, useEffect, useRef, useState } from "react";
import { Button, Group, Skeleton, Text } from "@mantine/core";
import { commands, type Block, type ChapterContent, type NodeRef, type ReadPosition, type Sentence } from "../lib/api";
import { MiniBoard } from "./MiniBoard";

export interface BookTextProps {
  bookId: number;
  content: ChapterContent;
  /** The sentence the reader is on. */
  cursor: ReadPosition;
  /** It is being read aloud right now. */
  reading: boolean;
  /** The book move the board shows. */
  node: NodeRef | null;
  onMove: (node: NodeRef, at: ReadPosition) => void;
  /** A move that is talked about, not played: show it as an arrow. */
  onMention: (fen: string, uci: string, at: ReadPosition) => void;
  onSentence: (at: ReadPosition) => void;
  onDiagram: (block: number) => void;
  /** Correct a diagram's position, or have AI read it from its picture.
   *  `figure` counts the chapter's diagrams. Absent when the chapter's
   *  diagrams can't be changed (a PGN book's come from its games). */
  onFixDiagram?: (figure: number, block: number) => void;
  onReadDiagram?: (figure: number, block: number) => void;
}

/** One of the book's own pictures (a diagram that couldn't be read as a
 *  position, or an illustration). */
export function BookImage({ bookId, name, alt }: { bookId: number; name: string; alt: string }) {
  const [url, setUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    let live = true;
    void commands.bookImage(bookId, name).then((r) => {
      if (!live) return;
      if (r.status === "ok") setUrl(r.data);
      else setFailed(true);
    });
    return () => {
      live = false;
    };
  }, [bookId, name]);
  if (failed) {
    return (
      <Text size="xs" c="dimmed">
        A picture that couldn't be shown.
      </Text>
    );
  }
  return url ? <img className="book-image" src={url} alt={alt} /> : <Skeleton className="loading-in" width={176} height={176} radius="sm" aria-label="Loading the picture" />;
}

const sameNode = (a: NodeRef | null, b: NodeRef) => a !== null && a.game === b.game && a.node === b.node;

interface ParaProps {
  sentences: Sentence[];
  index: number;
  /** The current sentence, when it is in this paragraph. */
  current: number | null;
  reading: boolean;
  /** The board's move, when it is written in this paragraph. */
  node: NodeRef | null;
  onMove: BookTextProps["onMove"];
  onMention: BookTextProps["onMention"];
  onSentence: BookTextProps["onSentence"];
}

const Para = memo(function Para({ sentences, index, current, reading, node, onMove, onMention, onSentence }: ParaProps) {
  return (
    <p className="book-para">
      {sentences.map((sentence, s) => {
        const at = { block: index, sentence: s };
        return (
          <span
            key={s}
            className="book-sentence"
            data-pos={`${index}:${s}`}
            data-current={current === s || undefined}
            data-reading={(current === s && reading) || undefined}
            onClick={() => onSentence(at)}
          >
            {sentence.spans.map((span, i) => {
              switch (span.type) {
                case "move":
                  return (
                    <button
                      key={i}
                      className="book-move"
                      data-main={span.main || undefined}
                      data-active={sameNode(node, span.node) || undefined}
                      onClick={(e) => {
                        e.stopPropagation();
                        onMove(span.node, at);
                      }}
                    >
                      {span.text}
                    </button>
                  );
                case "unplaced":
                  return (
                    <span key={i} className="book-unplaced" title="This move couldn't be placed on the board">
                      {span.text}
                    </span>
                  );
                case "mention":
                  return (
                    <button
                      key={i}
                      className="book-move book-mention"
                      title="Shown as an arrow: a move the text talks about"
                      onClick={(e) => {
                        e.stopPropagation();
                        onMention(span.fen, span.uci, at);
                      }}
                    >
                      {span.text}
                    </button>
                  );
                default:
                  return span.text;
              }
            })}
          </span>
        );
      })}
    </p>
  );
});

function blockHasNode(block: Block, node: NodeRef | null): boolean {
  if (!node || block.type !== "para") return false;
  return block.sentences.some((s) => s.spans.some((span) => span.type === "move" && sameNode(node, span.node)));
}

export function BookText({ bookId, content, cursor, reading, node, onMove, onMention, onSentence, onDiagram, onFixDiagram, onReadDiagram }: BookTextProps) {
  const root = useRef<HTMLDivElement>(null);

  // Keep the current sentence in view as the reading (or the arrow keys)
  // move through the text.
  useEffect(() => {
    const el = root.current?.querySelector(`[data-pos="${cursor.block}:${cursor.sentence}"]`);
    el?.scrollIntoView({ block: "nearest", behavior: "smooth" });
  }, [cursor.block, cursor.sentence]);

  // Which diagram each diagram block is, counting through the chapter.
  let figures = 0;
  return (
    <div className="book-text" ref={root} aria-label="Book text">
      {content.blocks.map((block, index) => {
        const figure = block.type === "diagram" ? figures++ : -1;
        switch (block.type) {
          case "heading":
            return (
              <h3
                key={index}
                className="book-heading book-sentence"
                data-pos={`${index}:0`}
                data-current={cursor.block === index || undefined}
                data-reading={(cursor.block === index && reading) || undefined}
                data-level={block.level}
                onClick={() => onSentence({ block: index, sentence: 0 })}
              >
                {block.text}
              </h3>
            );
          case "diagram":
            return (
              <figure key={index} className="book-diagram" data-pos={`${index}:0`}>
                {block.fen ? (
                  <button className="book-diagram-board" onClick={() => onDiagram(index)} aria-label="Show this diagram on the board">
                    <MiniBoard fen={block.fen} />
                  </button>
                ) : block.image ? (
                  <BookImage bookId={bookId} name={block.image} alt={block.caption ?? "A picture from the book"} />
                ) : (
                  <Text size="xs" c="dimmed">
                    A diagram whose position isn't known yet.
                  </Text>
                )}
                {block.caption && <figcaption>{block.caption}</figcaption>}
                {(onFixDiagram || onReadDiagram) && (
                  <Group gap={4} justify="center" className="book-diagram-actions">
                    {onReadDiagram && !block.fen && block.image && (
                      <Button size="compact-xs" variant="light" onClick={() => onReadDiagram(figure, index)}>
                        Read with AI
                      </Button>
                    )}
                    {onFixDiagram && (
                      <Button size="compact-xs" variant="subtle" color="gray" onClick={() => onFixDiagram(figure, index)}>
                        {block.fen ? "Correct…" : "Set the position…"}
                      </Button>
                    )}
                  </Group>
                )}
              </figure>
            );
          default:
            return (
              <Para
                key={index}
                sentences={block.sentences}
                index={index}
                current={cursor.block === index ? cursor.sentence : null}
                reading={reading}
                node={blockHasNode(block, node) ? node : null}
                onMove={onMove}
                onMention={onMention}
                onSentence={onSentence}
              />
            );
        }
      })}
    </div>
  );
}
