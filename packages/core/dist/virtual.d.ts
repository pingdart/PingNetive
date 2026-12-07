import type { CSSProperties, ReactNode } from "react";
export interface VirtualListProps<T> {
    data: readonly T[];
    renderItem: (item: T, index: number) => ReactNode;
    keyExtractor?: (item: T, index: number) => string;
    estimatedItemHeight?: number;
    estimatedItemSize?: number;
    overscan?: number;
    horizontal?: boolean;
    gap?: number;
    height?: number | string;
    width?: number | string;
    className?: string;
    style?: CSSProperties;
    onEndReached?: () => void;
    onEndReachedThreshold?: number;
    "aria-label"?: string;
}
export interface VirtualGridProps<T> {
    data: readonly T[];
    renderItem: (item: T, index: number) => ReactNode;
    keyExtractor?: (item: T, index: number) => string;
    columns?: number;
    numColumns?: number;
    estimatedItemHeight?: number;
    overscan?: number;
    gap?: number;
    height?: number | string;
    width?: number | string;
    className?: string;
    style?: CSSProperties;
    onEndReached?: () => void;
    onEndReachedThreshold?: number;
    "aria-label"?: string;
}
export interface VirtualSection<T> {
    title: string;
    key?: string;
    data: readonly T[];
}
export interface SectionListProps<T> {
    sections: readonly VirtualSection<T>[];
    renderItem: (item: T, index: number, section: VirtualSection<T>) => ReactNode;
    renderSectionHeader?: (section: VirtualSection<T>, sectionIndex: number) => ReactNode;
    keyExtractor?: (item: T, index: number) => string;
    estimatedItemHeight?: number;
    sectionHeaderHeight?: number;
    overscan?: number;
    gap?: number;
    height?: number | string;
    width?: number | string;
    className?: string;
    style?: CSSProperties;
    onEndReached?: () => void;
    onEndReachedThreshold?: number;
    "aria-label"?: string;
}
export interface VirtualWindowSlice {
    startRow: number;
    endRow: number;
    totalRows: number;
    startOffset: number;
    totalExtent: number;
}
/**
 * Pure O(#measuredDeltas) visible viewport window computation shared with Web VirtualList/Grid.
 * Handles fixed or variable measured sizes keyed cleanly by row index without scanning 100k items.
 */
export declare function computeVirtualWindow(opts: {
    totalItems: number;
    columns?: number;
    estimatedItemSize?: number;
    gap?: number;
    overscan?: number;
    scrollOffset: number;
    viewportExtent: number;
    measuredDeltaByRow?: ReadonlyMap<number, number>;
}): VirtualWindowSlice;
export declare function VirtualList<T>(props: VirtualListProps<T>): ReactNode;
export declare function VirtualGrid<T>(props: VirtualGridProps<T>): ReactNode;
export declare function SectionList<T>(props: SectionListProps<T>): ReactNode;
//# sourceMappingURL=virtual.d.ts.map