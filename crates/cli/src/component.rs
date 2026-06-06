use std::borrow::Cow;

pub type ComponentString = Cow<'static, str>;

pub trait Component {
    fn name(&self) -> ComponentString;

    fn children(&self) -> Vec<&dyn Component>;
}

#[cfg(test)]
mod tests {

    use super::*;

    struct TestComponent {
        name: ComponentString,
        children: Vec<Box<dyn Component>>,
    }

    impl TestComponent {
        fn new(name: impl Into<ComponentString>) -> Self {
            Self {
                name: name.into(),
                children: Vec::new(),
            }
        }
        fn add_child(&mut self, child: impl Component + 'static) {
            self.children.push(Box::new(child));
        }
    }

    impl Component for TestComponent {
        fn name(&self) -> ComponentString {
            self.name.clone()
        }

        fn children(&self) -> Vec<&dyn Component> {
            self.children.iter().map(|c| c.as_ref()).collect()
        }
    }

    #[test]
    fn test_name() {
        let component = TestComponent::new("foo");
        assert_eq!(component.name(), "foo");
    }

    #[test]
    fn test_children() {
        let mut component = TestComponent::new("foo");
        let child = TestComponent::new("child");
        component.add_child(child);
        assert_eq!(
            component
                .children()
                .iter()
                .map(|c| c.name())
                .collect::<Vec<ComponentString>>(),
            vec!["child".to_owned()]
        );
    }
}
