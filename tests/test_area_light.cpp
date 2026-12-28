#include "catch.hpp"

#include "../src/caffeine/ecs/Components3D.hpp"
#include "../src/caffeine/ecs/LightComponents.hpp"
#include "../src/caffeine/ecs/World.hpp"
#include "../src/caffeine/scene/LightingSystem.hpp"

using namespace Caffeine;

TEST_CASE("An area light takes its size from the component and the entity's scale", "[lighting][area]") {
    ECS::World world;
    ECS::Entity entity = world.create();
    world.add<ECS::Position3D>(entity).position = Vec3(1.0f, 2.0f, 3.0f);
    world.add<ECS::Scale3D>(entity).scale = Vec3(2.0f, 1.0f, 1.0f);
    world.add<ECS::LightComponent>(entity).intensity = 7.0f;
    auto& area = world.add<ECS::AreaLightComponent>(entity);
    area.width = 1.5f;
    area.height = 0.5f;

    Scene::LightingData lights;
    Scene::collectSceneLights(world, lights);
    REQUIRE(lights.areas.size() == 1);
    const Scene::AreaLightData& light = lights.areas[0];
    CHECK(light.right.x == Approx(1.5f));
    CHECK(light.up.y == Approx(0.25f));
    CHECK(light.direction().z == Approx(-1.0f));
    CHECK(light.position.y == Approx(2.0f));
    CHECK(light.intensity == Approx(7.0f));

    // The lamp round it is its body; a wall it hangs on, or a lamp somewhere else, is not.
    CHECK(light.litBody(Vec3(-0.5f, 1.7f, 3.0f), Vec3(2.5f, 2.3f, 3.1f)));
    CHECK_FALSE(light.litBody(Vec3(-9.0f, -9.0f, 3.0f), Vec3(9.0f, 9.0f, 3.1f)));
    CHECK_FALSE(light.litBody(Vec3(4.5f, 1.7f, 3.0f), Vec3(7.5f, 2.3f, 3.1f)));
}
