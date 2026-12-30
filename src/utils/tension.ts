import type { CollectionEntry } from "astro:content";
import { placeOf } from "./order";

export interface TensionDataPoint {
  label: string;
  tension: number;
  overall?: number;
  timestamp?: string;
}

/** Beats by scene, and in a scene by their own number. */
async function inOrder(beats: CollectionEntry<"beats">[]): Promise<CollectionEntry<"beats">[]> {
  const placed = await Promise.all(
    beats.map(async (beat) => ({ beat, scene: (await placeOf(beat.data.scene)).scene ?? Infinity }))
  );
  return placed
    .sort((a, b) =>
      a.scene === b.scene ? (a.beat.data.beatNumber || 0) - (b.beat.data.beatNumber || 0) : a.scene - b.scene
    )
    .map(({ beat }) => beat);
}

/**
 * Generate a scene/beat label from beat data
 */
async function generateBeatLabel(beat: CollectionEntry<"beats">, getEntry: any): Promise<string> {
  // Get beat number from first plot if available
  const beatNumber = beat.data.plots && beat.data.plots.length > 0 ? beat.data.plots[0].beatNumber : undefined;
  
  // Debug logging
  console.log(`generateBeatLabel called for beat ${beat.id}:`, {
    beatNumber,
    scene: beat.data.scene,
    sceneType: typeof beat.data.scene
  });
  
  if (!beatNumber) {
    console.log(`No beat number found, fallback: b?`);
    return 'b?';
  }
  
  const { scene } = await placeOf(beat.data.scene);
  if (scene) return `s${scene}b${beatNumber}`;
  
  console.log(`No scene found, fallback: b${beatNumber}`);
  return `b${beatNumber}`;
}

/**
 * Extract tension data from beats for a specific plot
 */
export async function extractTensionData(
  beats: CollectionEntry<"beats">[],
  plotName?: string,
  getEntry: any
): Promise<TensionDataPoint[]> {
  const tensionData: TensionDataPoint[] = [];
  
  // Sort beats by scene and beat number
  const sortedBeats = await inOrder(beats);
  
  for (const beat of sortedBeats) {
    const tension = beat.data.tension;
    
    if (plotName && tension && typeof tension === 'object' && tension.byPlot?.[plotName]) {
      // Specific plot tension
      tensionData.push({
        label: plotName,
        tension: tension.byPlot[plotName],
        overall: tension.overall,
        timestamp: await generateBeatLabel(beat, getEntry)
      });
    } else if (!plotName && tension && typeof tension === 'object' && tension.overall) {
      // Overall tension only
      tensionData.push({
        label: 'Overall',
        tension: tension.overall,
        timestamp: await generateBeatLabel(beat, getEntry)
      });
    } else if (!plotName && tension && typeof tension === 'number') {
      // Simple overall tension
      tensionData.push({
        label: 'Overall',
        tension: tension,
        timestamp: await generateBeatLabel(beat, getEntry)
      });
    }
  }
  
  return tensionData;
}

/**
 * Extract tension data for all plots in a collection of beats
 */
export async function extractAllPlotTensionData(
  beats: CollectionEntry<"beats">[],
  getEntry: any
): Promise<TensionDataPoint[]> {
  const tensionData: TensionDataPoint[] = [];
  
  // Sort beats by scene and beat number
  const sortedBeats = await inOrder(beats);
  
  // Create data points for each beat
  for (const beat of sortedBeats) {
    const tension = beat.data.tension;
    const timestamp = await generateBeatLabel(beat, getEntry);
    
    // Add overall tension if available
    if (tension && typeof tension === 'object' && tension.overall) {
      tensionData.push({
        label: 'Overall',
        tension: tension.overall,
        timestamp
      });
    } else if (tension && typeof tension === 'number') {
      tensionData.push({
        label: 'Overall',
        tension: tension,
        timestamp
      });
    }
    
    // Add plot-specific tensions
    if (tension && typeof tension === 'object' && tension.byPlot) {
      Object.entries(tension.byPlot).forEach(([plotName, plotTension]) => {
        tensionData.push({
          label: plotName,
          tension: plotTension,
          timestamp
        });
      });
    }
  }
  
  return tensionData;
}

/**
 * Group tension data by plot for multi-line graphs
 */
export function groupTensionByPlot(data: TensionDataPoint[]): Map<string, TensionDataPoint[]> {
  const grouped = new Map<string, TensionDataPoint[]>();
  
  data.forEach(point => {
    if (!grouped.has(point.label)) {
      grouped.set(point.label, []);
    }
    grouped.get(point.label)!.push(point);
  });
  
  return grouped;
}

/**
 * Extract tension data for beats in a specific episode
 */
export async function extractEpisodeTensionData(
  beats: CollectionEntry<"beats">[],
  episodeId: string,
  getEntry: any
): Promise<TensionDataPoint[]> {
  const tensionData: TensionDataPoint[] = [];
  
  // Filter beats for this episode
  const episodeBeats = beats.filter(beat => {
    const scene = typeof beat.data.scene === 'string' ? beat.data.scene : beat.data.scene?.id || '';
    return scene.includes(`episode-${episodeId}/`);
  });
  
  // Sort beats by scene and beat number
  const sortedBeats = await inOrder(episodeBeats);
  
  return extractAllPlotTensionData(sortedBeats, getEntry);
}

/**
 * Create tension data for scene-level visualization
 */
export async function createSceneTensionData(
  beats: CollectionEntry<"beats">[],
  getEntry: any
): Promise<TensionDataPoint[]> {
  const sceneData = new Map<string, { tensions: number[]; overallTensions: number[] }>();
  
  // Group beats by scene
  for (const beat of beats) {
    const scene = await generateBeatLabel(beat, getEntry);
    const tension = beat.data.tension;
    
    if (!sceneData.has(scene)) {
      sceneData.set(scene, { tensions: [], overallTensions: [] });
    }
    
    const sceneInfo = sceneData.get(scene)!;
    
    if (tension && typeof tension === 'object' && tension.overall) {
      sceneInfo.overallTensions.push(tension.overall);
    } else if (tension && typeof tension === 'number') {
      sceneInfo.overallTensions.push(tension);
    }
    
    if (tension && typeof tension === 'object' && tension.byPlot) {
      Object.entries(tension.byPlot).forEach(([plotName, plotTension]) => {
        sceneInfo.tensions.push(plotTension);
      });
    }
  }
  
  // Calculate average tension per scene
  const result: TensionDataPoint[] = [];
  sceneData.forEach((data, scene) => {
    const avgTension = data.tensions.length > 0 
      ? data.tensions.reduce((a, b) => a + b, 0) / data.tensions.length 
      : 0;
    
    const avgOverall = data.overallTensions.length > 0
      ? data.overallTensions.reduce((a, b) => a + b, 0) / data.overallTensions.length
      : 0;
    
    result.push({
      label: 'Scene Average',
      tension: Math.round(avgTension * 10) / 10,
      overall: Math.round(avgOverall * 10) / 10,
      timestamp: scene.split('/').pop()?.replace('.mdx', '') || scene
    });
  });
  
  return result;
}
