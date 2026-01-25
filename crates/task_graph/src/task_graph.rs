use std::collections::{HashMap, HashSet, VecDeque};
use std::future::Future;
use std::pin::Pin;

use gpui::{App, AsyncApp, Task};

pub type TaskId = &'static str;

pub type TaskFn = fn(&mut App) -> Option<Pin<Box<dyn Future<Output = ()> + Send + 'static>>>;

pub struct BootTask {
    pub id: TaskId,
    pub dependencies: &'static [TaskId],
    pub run: TaskFn,
}

inventory::collect!(BootTask);

pub struct TaskGraph {
    tasks: HashMap<TaskId, &'static BootTask>,
    execution_order: Vec<TaskId>,
}

impl TaskGraph {
    pub fn new() -> Self {
        let mut graph = Self {
            tasks: HashMap::new(),
            execution_order: Vec::new(),
        };
        graph.collect_tasks();
        graph
    }

    fn collect_tasks(&mut self) {
        for task in inventory::iter::<BootTask> {
            self.tasks.insert(task.id, task);
        }

        self.compute_execution_order();
    }

    fn compute_execution_order(&mut self) {
        let mut in_degree: HashMap<TaskId, usize> = HashMap::new();
        let mut dependents: HashMap<TaskId, Vec<TaskId>> = HashMap::new();

        for (id, _) in &self.tasks {
            in_degree.entry(*id).or_insert(0);
            dependents.entry(*id).or_insert_with(Vec::new);
        }

        for (id, task) in &self.tasks {
            for dep in task.dependencies {
                if self.tasks.contains_key(dep) {
                    *in_degree.entry(*id).or_insert(0) += 1;
                    dependents.entry(*dep).or_insert_with(Vec::new).push(*id);
                }
            }
        }

        let mut queue: VecDeque<TaskId> = VecDeque::new();
        for (id, &degree) in &in_degree {
            if degree == 0 {
                queue.push_back(*id);
            }
        }

        let mut order = Vec::new();
        while let Some(id) = queue.pop_front() {
            order.push(id);

            if let Some(deps) = dependents.get(&id) {
                for dependent in deps {
                    if let Some(degree) = in_degree.get_mut(dependent) {
                        *degree -= 1;
                        if *degree == 0 {
                            queue.push_back(*dependent);
                        }
                    }
                }
            }
        }

        self.execution_order = order;
    }

    pub fn execution_order(&self) -> &[TaskId] {
        &self.execution_order
    }

    pub fn get_task(&self, id: TaskId) -> Option<&'static BootTask> {
        self.tasks.get(id).copied()
    }

    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    pub fn has_circular_dependency(&self) -> bool {
        self.execution_order.len() != self.tasks.len()
    }
}

impl Default for TaskGraph {
    fn default() -> Self {
        Self::new()
    }
}

pub struct TaskExecutor {
    graph: TaskGraph,
    completed: HashSet<TaskId>,
}

impl TaskExecutor {
    pub fn new() -> Self {
        Self {
            graph: TaskGraph::new(),
            completed: HashSet::new(),
        }
    }

    pub fn from_graph(graph: TaskGraph) -> Self {
        Self {
            graph,
            completed: HashSet::new(),
        }
    }

    pub fn run_all(&mut self, cx: &mut App) -> Task<()> {
        if self.graph.has_circular_dependency() {
            return Task::ready(());
        }

        let mut async_tasks: Vec<Pin<Box<dyn Future<Output = ()> + Send + 'static>>> = Vec::new();

        for task_id in self.graph.execution_order().to_vec() {
            if self.completed.contains(&task_id) {
                continue;
            }

            if let Some(task) = self.graph.get_task(task_id) {
                if let Some(future) = (task.run)(cx) {
                    async_tasks.push(future);
                }
                self.completed.insert(task_id);
            }
        }

        if async_tasks.is_empty() {
            return Task::ready(());
        }

        cx.spawn(async move |_cx: &mut AsyncApp| {
            for task in async_tasks {
                task.await;
            }
        })
    }

    pub fn run_task(&mut self, id: TaskId, cx: &mut App) -> Option<Task<()>> {
        if self.completed.contains(&id) {
            return None;
        }

        let task = self.graph.get_task(id)?;

        for dep in task.dependencies {
            if !self.completed.contains(dep) {
                self.run_task(dep, cx);
            }
        }

        let result = if let Some(future) = (task.run)(cx) {
            Some(cx.spawn(async move |_cx: &mut AsyncApp| {
                future.await;
            }))
        } else {
            None
        };

        self.completed.insert(id);
        result
    }

    pub fn is_completed(&self, id: TaskId) -> bool {
        self.completed.contains(&id)
    }

    pub fn completed_count(&self) -> usize {
        self.completed.len()
    }

    pub fn total_count(&self) -> usize {
        self.graph.task_count()
    }

    pub fn reset(&mut self) {
        self.completed.clear();
    }
}

impl Default for TaskExecutor {
    fn default() -> Self {
        Self::new()
    }
}

#[macro_export]
macro_rules! define_boot_task {
    (
        id: $id:expr,
        dependencies: [$($dep:expr),* $(,)?],
        run: $run:expr $(,)?
    ) => {
        $crate::private::inventory::submit! {
            $crate::BootTask {
                id: $id,
                dependencies: &[$($dep),*],
                run: $run,
            }
        }
    };

    (
        id: $id:expr,
        run: $run:expr $(,)?
    ) => {
        $crate::define_boot_task! {
            id: $id,
            dependencies: [],
            run: $run,
        }
    };
}

pub mod private {
    pub use inventory;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_task_graph_creation() {
        let graph = TaskGraph::new();
        assert!(!graph.has_circular_dependency());
    }

    #[test]
    fn test_task_executor_creation() {
        let executor = TaskExecutor::new();
        assert_eq!(executor.completed_count(), 0);
    }
}
