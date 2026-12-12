import { diffText, type DiffResult } from './historyDiff';

// A small structural type avoids mixing the conflicting DOM and WebWorker libs
// in the desktop's shared TypeScript configuration.
const scope = globalThis as unknown as {
  onmessage: (event: MessageEvent<unknown>) => void;
  postMessage: (result: DiffResult | { error: string }) => void;
};

scope.onmessage = ({ data }) => {
  try {
    if (typeof data !== 'object' || data === null || !('left' in data) || !('right' in data)
      || typeof data.left !== 'string' || typeof data.right !== 'string') {
      throw new Error('差异比较需要两段文本。');
    }
    scope.postMessage(diffText(data.left, data.right));
  } catch (error) {
    scope.postMessage({ error: error instanceof Error ? error.message : '无法完成差异比较。' });
  }
};
